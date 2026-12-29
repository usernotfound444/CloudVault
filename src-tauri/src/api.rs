use crate::{
    auth::{self, Secret},
    crypto,
    engine::{self, StateData},
    files,
    model::*,
    providers::Provider,
    scheduler,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::atomic::Ordering};
use tauri::{AppHandle, Emitter, State};

type Reply<T> = std::result::Result<T, String>;
fn reply<T>(r: Result<T>) -> Reply<T> {
    r.map_err(|e| format!("{e:#}"))
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub name: String,
    pub total: u64,
    pub available: u64,
}
fn disks() -> Vec<Disk> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
    };
    let mut result = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let name = format!("{}:\\", (b'A' + i as u8) as char);
            let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            if GetDriveTypeW(w.as_ptr()) != 3 {
                continue;
            }
            let (mut available, mut total, mut free) = (0, 0, 0);
            if GetDiskFreeSpaceExW(w.as_ptr(), &mut available, &mut total, &mut free) != 0 {
                result.push(Disk {
                    name,
                    total,
                    available,
                });
            }
        }
    }
    result
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    accounts: Vec<Account>,
    jobs: Vec<Job>,
    snapshots: Vec<Snapshot>,
    disks: Vec<Disk>,
}
#[tauri::command]
pub fn bootstrap(state: State<'_, StateData>) -> Reply<Bootstrap> {
    reply((|| {
        Ok(Bootstrap {
            accounts: state.db.list("account")?,
            jobs: state.db.list("job")?,
            snapshots: state.db.list("snapshot")?,
            disks: disks(),
        })
    })())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectInput {
    provider: String,
    label: String,
    client_id: Option<String>,
    client_secret: Option<String>,
    endpoint: Option<String>,
    username: Option<String>,
    password: Option<String>,
    bucket: Option<String>,
    region: Option<String>,
}
#[tauri::command]
pub async fn connect_account(state: State<'_, StateData>, input: ConnectInput) -> Reply<Account> {
    reply(
        async {
            let mut secret = Secret::blank(&input.provider);
            secret.client_id = input.client_id;
            secret.client_secret = input.client_secret;
            secret.endpoint = input.endpoint;
            secret.username = input.username;
            secret.password = input.password;
            secret.bucket = input.bucket;
            secret.region = input.region;
            match secret.provider.as_str() {
                "google" | "onedrive" | "dropbox" => {
                    secret = auth::authorize(secret).await?;
                }
                "webdav" => {
                    auth::endpoint(
                        secret
                            .endpoint
                            .as_deref()
                            .context("Enter an HTTPS WebDAV endpoint")?,
                    )?;
                    ensure!(
                        secret.username.as_ref().is_some_and(|s| !s.is_empty())
                            && secret.password.as_ref().is_some_and(|s| !s.is_empty()),
                        "Enter WebDAV credentials"
                    );
                }
                "s3" => {
                    auth::endpoint(
                        secret
                            .endpoint
                            .as_deref()
                            .context("Enter an HTTPS S3 endpoint")?,
                    )?;
                    ensure!(
                        secret.username.as_ref().is_some_and(|s| !s.is_empty())
                            && secret.password.as_ref().is_some_and(|s| !s.is_empty())
                            && secret.bucket.as_ref().is_some_and(|s| !s.is_empty())
                            && secret.region.as_ref().is_some_and(|s| !s.is_empty()),
                        "Enter S3 credentials, bucket, and region"
                    );
                }
                _ => anyhow::bail!("Unsupported provider"),
            }
            let id = uuid::Uuid::new_v4().to_string();
            let label: String = if input.label.trim().is_empty() {
                match secret.provider.as_str() {
                    "google" => "Google Drive",
                    "onedrive" => "OneDrive",
                    "dropbox" => "Dropbox",
                    "s3" => "S3 storage",
                    _ => "WebDAV",
                }
                .into()
            } else {
                input.label.trim().chars().take(80).collect()
            };
            let account = Provider::new(secret.clone())?.account(&id, &label).await?;
            auth::save(&id, &secret)?;
            if let Err(e) = state.db.put("account", &id, &account) {
                let _ = auth::remove(&id);
                return Err(e);
            }
            state.db.audit("account.connected", &id)?;
            Ok(account)
        }
        .await,
    )
}
#[tauri::command]
pub async fn refresh_account(state: State<'_, StateData>, id: String) -> Reply<Account> {
    reply(
        async {
            let old: Account = state.db.get("account", &id)?;
            let account = Provider::for_account(&id)
                .await?
                .account(&id, &old.label)
                .await?;
            state.db.put("account", &id, &account)?;
            Ok(account)
        }
        .await,
    )
}
#[tauri::command]
pub async fn disconnect_account(state: State<'_, StateData>, id: String) -> Reply<()> {
    reply(
        async {
            let _: Account = state.db.get("account", &id)?;
            ensure!(
                !state
                    .db
                    .list::<Job>("job")?
                    .iter()
                    .any(|j| j.account_id == id),
                "Remove jobs using this account first"
            );
            auth::revoke(&id).await?;
            state.db.remove("account", &id)?;
            state.db.audit("account.disconnected", &id)?;
            Ok(())
        }
        .await,
    )
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInput {
    id: Option<String>,
    name: String,
    account_id: String,
    roots: Vec<String>,
    encrypted: bool,
    interval: Option<String>,
    ac_only: bool,
}
#[tauri::command]
pub async fn save_job(state: State<'_, StateData>, input: JobInput) -> Reply<Job> {
    reply(
        async {
            ensure!(
                !input.name.trim().is_empty() && input.name.chars().count() <= 100,
                "Enter a job name of up to 100 characters"
            );
            let _: Account = state.db.get("account", &input.account_id)?;
            ensure!(
                !input.roots.is_empty(),
                "Select at least one file or folder"
            );
            for r in &input.roots {
                let p = Path::new(r);
                ensure!(p.is_absolute() && p.exists(), "A source is unavailable");
                files::ensure_no_links(p)?;
            }
            scheduler::validate(input.interval.as_deref())?;
            let old: Option<Job> = if let Some(id) = &input.id {
                Some(state.db.get("job", id)?)
            } else {
                None
            };
            let id = old
                .as_ref()
                .map(|j| j.id.clone())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let key_id = if input.encrypted {
                match old.as_ref().and_then(|j| j.key_id.clone()) {
                    Some(k) => Some(k),
                    None => Some(crypto::create_key()?),
                }
            } else {
                None
            };
            let job = Job {
                id: id.clone(),
                name: input.name.trim().into(),
                account_id: input.account_id,
                roots: input.roots,
                encrypted: input.encrypted,
                key_id,
                interval: input.interval,
                ac_only: input.ac_only,
                last_run: old.as_ref().and_then(|j| j.last_run.clone()),
            };
            state.db.put("job", &id, &job)?;
            let copy = job.clone();
            let root = state.root.clone();
            let result =
                tokio::task::spawn_blocking(move || scheduler::configure(&copy, &root)).await?;
            if let Err(e) = result {
                if let Some(old) = old {
                    state.db.put("job", &id, &old)?;
                } else {
                    state.db.remove("job", &id)?;
                }
                return Err(e);
            }
            Ok(job)
        }
        .await,
    )
}
#[tauri::command]
pub fn delete_job(state: State<'_, StateData>, id: String) -> Reply<()> {
    reply((|| {
        let _: Job = state.db.get("job", &id)?;
        scheduler::remove(&id)?;
        state.db.remove("job", &id)?;
        Ok(())
    })())
}
pub fn launch(app: AppHandle, state: StateData, id: String, allow_mass_change: bool) {
    tauri::async_runtime::spawn(async move {
        let event_app = app.clone();
        let event_id = id.clone();
        let result = engine::backup_with_approval(&state, &id, allow_mass_change, move |p| {
            let _ = event_app.emit("vault-progress", p);
        })
        .await;
        state.forget_control(&id);
        match result {
            Ok(s) => {
                let _ = app.emit("vault-complete", s);
            }
            Err(e) => {
                let _ = app.emit(
                    "vault-error",
                    serde_json::json!({"jobId":event_id,"message":format!("{e:#}")}),
                );
            }
        }
    });
}
#[tauri::command]
pub fn start_backup(
    app: AppHandle,
    state: State<'_, StateData>,
    id: String,
    allow_mass_change: Option<bool>,
) -> Reply<()> {
    reply((|| {
        let _: Job = state.db.get("job", &id)?;
        let mut controls = state.controls.lock().unwrap();
        ensure!(!controls.contains_key(&id), "Job is already running");
        controls.insert(
            id.clone(),
            std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)),
        );
        drop(controls);
        launch(
            app,
            (*state).clone(),
            id,
            allow_mass_change.unwrap_or(false),
        );
        Ok(())
    })())
}
#[tauri::command]
pub fn control_backup(state: State<'_, StateData>, id: String, action: String) -> Reply<()> {
    reply((|| {
        let controls = state.controls.lock().unwrap();
        let c = controls.get(&id).context("No active backup")?;
        let value = match action.as_str() {
            "pause" => 1,
            "resume" => 0,
            "cancel" => 2,
            _ => anyhow::bail!("Invalid action"),
        };
        c.store(value, Ordering::Release);
        Ok(())
    })())
}
#[tauri::command]
pub fn manifest(state: State<'_, StateData>, id: String) -> Reply<Manifest> {
    reply(state.db.get("manifest", &id))
}
#[tauri::command]
pub async fn discover_backups(
    state: State<'_, StateData>,
    account_id: String,
) -> Reply<Vec<Snapshot>> {
    reply(engine::discover(&state, &account_id).await)
}
#[tauri::command]
pub async fn restore_backup(
    state: State<'_, StateData>,
    id: String,
    selected: Vec<String>,
    destination: String,
    conflict: String,
    approved: bool,
    original: bool,
) -> Reply<usize> {
    reply(
        async {
            ensure!(approved, "Review and approve the restore first");
            ensure!(
                matches!(conflict.as_str(), "skip" | "keep" | "replace"),
                "Invalid conflict policy"
            );
            let s: Snapshot = state.db.get("snapshot", &id)?;
            if original {
                return engine::restore_original(&state, &s, &selected, &conflict).await;
            }
            engine::restore(&state, &s, &selected, Path::new(&destination), &conflict).await
        }
        .await,
    )
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    path: String,
    source: String,
    size: u64,
}
#[tauri::command]
pub fn cleanup_candidates(state: State<'_, StateData>, id: String) -> Reply<Vec<Candidate>> {
    reply((|| {
        let m: Manifest = state.db.get("manifest", &id)?;
        let job: Job = state.db.get("job", &m.job_id)?;
        let roots: Vec<String> = state
            .db
            .get("snapshot_roots", &id)
            .context("Imported backups cannot be used for cleanup")?;
        ensure!(roots == job.roots, "Source directories have changed");
        let mut out = Vec::new();
        for e in m.entries {
            let p = engine::source_for(&job, &e.path)?;
            if files::protected(&p) || files::ensure_no_links(&p).is_err() {
                continue;
            }
            if let Ok(meta) = std::fs::symlink_metadata(&p) {
                if meta.is_file()
                    && meta.len() == e.size
                    && files::modified(&meta).ok() == Some(e.modified)
                {
                    out.push(Candidate {
                        path: e.path,
                        source: p.display().to_string(),
                        size: e.size,
                    });
                }
            }
        }
        Ok(out)
    })())
}
#[tauri::command]
pub async fn recycle_files(
    state: State<'_, StateData>,
    id: String,
    paths: Vec<String>,
    approved: bool,
) -> Reply<usize> {
    reply(
        async {
            ensure!(approved, "Review and approve the selected files first");
            let s: Snapshot = state.db.get("snapshot", &id)?;
            engine::cleanup(&state, &s, &paths).await
        }
        .await,
    )
}
#[tauri::command]
pub fn export_recovery(
    state: State<'_, StateData>,
    key_id: String,
    password: String,
    path: String,
) -> Reply<()> {
    reply((|| {
        let jobs = state.db.list::<Job>("job")?;
        let snapshots = state.db.list::<Snapshot>("snapshot")?;
        ensure!(
            jobs.iter().any(|j| j.key_id.as_deref() == Some(&key_id))
                || snapshots
                    .iter()
                    .any(|s| s.key_id.as_deref() == Some(&key_id)),
            "Key does not belong to this workspace"
        );
        crypto::export_key(&key_id, &password, Path::new(&path))?;
        let imported = crypto::import_key(Path::new(&path), &password)?;
        ensure!(imported == key_id, "Recovery key verification failed");
        state.db.put("key_verified", &key_id, &true)?;
        Ok(())
    })())
}
#[tauri::command]
pub fn import_recovery(path: String, password: String) -> Reply<String> {
    reply(crypto::import_key(Path::new(&path), &password))
}
#[tauri::command]
pub async fn remote_list(id: String, parent: String) -> Reply<Vec<RemoteItem>> {
    reply(async { Provider::for_account(&id).await?.list(&parent).await }.await)
}
#[tauri::command]
pub async fn download_remote(
    state: State<'_, StateData>,
    id: String,
    item_id: String,
    path: String,
    approved: bool,
) -> Reply<()> {
    reply(
        async {
            ensure!(approved, "Confirm the download first");
            let dest = Path::new(&path);
            ensure!(dest.is_absolute(), "Choose an absolute destination");
            files::ensure_no_links(dest)?;
            let parent = dest.parent().context("Invalid destination")?;
            let temp = tempfile::NamedTempFile::new_in(parent)?;
            Provider::for_account(&id)
                .await?
                .download(&item_id, temp.path())
                .await?;
            temp.as_file().sync_all()?;
            temp.persist_noclobber(dest).map_err(|e| e.error)?;
            state.db.audit("download.completed", &id)?;
            Ok(())
        }
        .await,
    )
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    files: usize,
    bytes: u64,
    groups: Vec<Group>,
    largest: Vec<Candidate>,
    warnings: Vec<String>,
}
#[derive(Serialize)]
pub struct Group {
    name: String,
    bytes: u64,
    count: usize,
}
#[tauri::command]
pub async fn analyze_storage(roots: Vec<String>) -> Reply<Analysis> {
    reply(
        async {
            ensure!(!roots.is_empty(), "Select a directory to analyze");
            tokio::task::spawn_blocking(move || -> Result<Analysis> {
                let (items, warnings) = files::scan(&roots)?;
                let mut groups = std::collections::HashMap::<String, (u64, usize)>::new();
                let bytes = items.iter().map(|f| f.size).sum();
                for f in &items {
                    let ext = f
                        .source
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("other")
                        .to_ascii_lowercase();
                    let group = groups.entry(ext).or_default();
                    group.0 += f.size;
                    group.1 += 1;
                }
                let mut groups: Vec<_> = groups
                    .into_iter()
                    .map(|(name, (bytes, count))| Group { name, bytes, count })
                    .collect();
                groups.sort_by_key(|g| std::cmp::Reverse(g.bytes));
                let mut largest = items.clone();
                largest.sort_by_key(|f| std::cmp::Reverse(f.size));
                let largest = largest
                    .into_iter()
                    .take(200)
                    .map(|f| Candidate {
                        path: f.relative,
                        source: f.source.display().to_string(),
                        size: f.size,
                    })
                    .collect();
                Ok(Analysis {
                    files: items.len(),
                    bytes,
                    groups,
                    largest,
                    warnings,
                })
            })
            .await?
        }
        .await,
    )
}
#[tauri::command]
pub fn export_report(state: State<'_, StateData>, path: String, format: String) -> Reply<()> {
    reply((|| {
        let snapshots: Vec<Snapshot> = state.db.list("snapshot")?;
        let data = if format == "json" {
            serde_json::to_vec_pretty(&snapshots)?
        } else {
            ensure!(format == "csv", "Unsupported report format");
            let mut s = String::from("Snapshot,Job,Created,Files,Bytes\r\n");
            for a in snapshots {
                let name = if a.job_name.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                    format!("'{}", a.job_name)
                } else {
                    a.job_name
                };
                s.push_str(&format!(
                    "{},\"{}\",{},{},{}\r\n",
                    a.id,
                    name.replace('"', "\"\""),
                    a.created,
                    a.file_count,
                    a.bytes
                ));
            }
            s.into_bytes()
        };
        files::write_new(Path::new(&path), &data)
    })())
}
#[tauri::command]
pub fn export_config(state: State<'_, StateData>, path: String) -> Reply<()> {
    reply((|| {
        let jobs: Vec<Job> = state.db.list("job")?;
        let data = serde_json::to_vec_pretty(&serde_json::json!({"format":1,"jobs":jobs}))?;
        files::write_new(Path::new(&path), &data)
    })())
}

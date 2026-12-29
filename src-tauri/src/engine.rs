use crate::{
    crypto,
    db::Db,
    files::{self, LocalFile},
    model::*,
    providers::Provider,
};
use anyhow::{bail, ensure, Context, Result};
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[derive(Clone)]
pub struct StateData {
    pub db: Arc<Db>,
    pub root: PathBuf,
    pub controls: Arc<Mutex<HashMap<String, Arc<AtomicU8>>>>,
}
impl StateData {
    pub fn open() -> Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is unavailable")?;
        let root = PathBuf::from(base).join("ChandanLabs").join("CloudVault");
        fs::create_dir_all(root.join("work"))?;
        Ok(Self {
            db: Arc::new(Db::open(&root.join("vault.sqlite"))?),
            root,
            controls: Default::default(),
        })
    }
    pub fn control(&self, id: &str) -> Arc<AtomicU8> {
        self.controls
            .lock()
            .unwrap()
            .entry(id.into())
            .or_insert_with(|| Arc::new(AtomicU8::new(0)))
            .clone()
    }
    pub fn forget_control(&self, id: &str) {
        self.controls.lock().unwrap().remove(id);
    }
}
fn uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
async fn gate(control: &AtomicU8) -> Result<()> {
    loop {
        match control.load(Ordering::Acquire) {
            0 => return Ok(()),
            1 => tokio::time::sleep(Duration::from_millis(200)).await,
            _ => bail!("Operation cancelled"),
        }
    }
}
async fn controlled<T>(
    control: &AtomicU8,
    future: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::pin!(future);
    loop {
        gate(control).await?;
        tokio::select! {
            r=&mut future=>return r,
            _=tokio::time::sleep(Duration::from_millis(200))=>{}
        }
    }
}
struct HashWriter {
    hash: Sha256,
    size: u64,
}
impl HashWriter {
    fn new() -> Self {
        Self {
            hash: Sha256::new(),
            size: 0,
        }
    }
    fn finish(self) -> (String, u64) {
        (format!("{:x}", self.hash.finalize()), self.size)
    }
}
impl Write for HashWriter {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.hash.update(b);
        self.size += b.len() as u64;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn file_plain_hash(path: &Path, key_id: Option<&str>) -> Result<(String, u64)> {
    if let Some(id) = key_id {
        let key = crypto::load_key(id)?;
        let mut writer = HashWriter::new();
        crypto::decrypt_stream(fs::File::open(path)?, &mut writer, &key)?;
        Ok(writer.finish())
    } else {
        files::hash_reader(fs::File::open(path)?)
    }
}
async fn verify_object(
    provider: &Provider,
    id: &str,
    expected: &Entry,
    key_id: Option<&str>,
    work: &Path,
) -> Result<()> {
    let temp = tempfile::tempdir_in(work)?;
    let path = temp.path().join("download");
    provider.download(id, &path).await?;
    let key = key_id.map(str::to_owned);
    let path2 = path.clone();
    let (hash, size) =
        tokio::task::spawn_blocking(move || file_plain_hash(&path2, key.as_deref())).await??;
    ensure!(
        hash == expected.sha256 && size == expected.size,
        "Remote content failed SHA-256 verification"
    );
    Ok(())
}
fn lock_job(root: &Path, id: &str) -> Result<fs::File> {
    ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid job ID");
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("work").join(format!("{id}.lock")))?;
    f.try_lock_exclusive()
        .context("This backup job is already running")?;
    Ok(f)
}
fn stage_encrypted(file: &LocalFile, key_id: &str, stage: &Path, hash: &str) -> Result<()> {
    if stage.exists() {
        let (existing, size) = file_plain_hash(stage, Some(key_id))?;
        if existing == hash && size == file.size {
            return Ok(());
        }
        fs::remove_file(stage)?;
    }
    let key = crypto::load_key(key_id)?;
    let temp = tempfile::NamedTempFile::new_in(stage.parent().context("Invalid staging path")?)?;
    crypto::encrypt_file(&file.source, temp.path(), &key)?;
    let (encrypted_hash, size) = file_plain_hash(temp.path(), Some(key_id))?;
    ensure!(
        encrypted_hash == hash && size == file.size && files::unchanged(file)?,
        "File changed while encrypting"
    );
    temp.persist_noclobber(stage).map_err(|e| e.error)?;
    Ok(())
}
pub async fn backup(
    state: &StateData,
    job_id: &str,
    notify: impl Fn(Progress),
) -> Result<Snapshot> {
    backup_with_approval(state, job_id, false, notify).await
}
pub async fn backup_with_approval(
    state: &StateData,
    job_id: &str,
    allow_mass_change: bool,
    notify: impl Fn(Progress),
) -> Result<Snapshot> {
    let _lock = lock_job(&state.root, job_id)?;
    let control = state.control(job_id);
    let result = backup_inner(state, job_id, &control, &notify, allow_mass_change).await;
    state.forget_control(job_id);
    match &result {
        Ok(_) => {
            let _ = state.db.audit("backup.completed", job_id);
        }
        Err(_) => {
            let _ = state.db.audit("backup.failed", job_id);
        }
    }
    result
}
async fn backup_inner(
    state: &StateData,
    job_id: &str,
    control: &AtomicU8,
    notify: &impl Fn(Progress),
    allow_mass_change: bool,
) -> Result<Snapshot> {
    let mut job: Job = state.db.get("job", job_id)?;
    ensure!(!job.roots.is_empty(), "Select at least one source");
    let mut provider = Provider::for_account(&job.account_id).await?;
    let root = provider.folder("root", "CloudVault").await?;
    let objects = provider.folder(&root, "Backups").await?;
    let manifests = provider.folder(&root, "Manifests").await?;
    if job.encrypted {
        crypto::load_key(job.key_id.as_deref().context("Missing encryption key")?)?;
    }
    notify(Progress {
        job_id: job_id.into(),
        phase: "Scanning".into(),
        current: String::new(),
        completed: 0,
        total: 0,
        bytes: 0,
    });
    let roots = job.roots.clone();
    let (local, errors) = tokio::task::spawn_blocking(move || files::scan(&roots)).await??;
    if !errors.is_empty() {
        bail!(
            "Scan stopped with {} error(s). First error: {}",
            errors.len(),
            errors[0]
        );
    }
    ensure!(
        !local.is_empty(),
        "No files were found in the selected sources"
    );
    if !allow_mass_change {
        if let Some(previous) = state
            .db
            .list::<Snapshot>("snapshot")?
            .into_iter()
            .find(|s| s.job_id == job_id)
        {
            let manifest: Manifest = state.db.get("manifest", &previous.id)?;
            if let Some(message) = mass_change(&manifest.entries, &local) {
                bail!("Mass-change review required. {message}");
            }
        }
    }
    let mut entries = Vec::with_capacity(local.len());
    let mut bytes = 0u64;
    for f in &local {
        gate(control).await?;
        provider = Provider::for_account(&job.account_id).await?;
        files::ensure_no_links(&f.source)?;
        ensure!(
            files::unchanged(f)?,
            "Source changed before backup: {}",
            f.relative
        );
        let p = f.source.clone();
        let hash = controlled(control, async move {
            tokio::task::spawn_blocking(move || files::hash_file(&p)).await?
        })
        .await?;
        notify(Progress {
            job_id: job_id.into(),
            phase: "Backing up".into(),
            current: f.relative.clone(),
            completed: entries.len(),
            total: local.len(),
            bytes,
        });
        let cached: Option<Entry> = state.db.find_checkpoint(job_id, &f.relative, &hash)?;
        let mut entry = Entry {
            path: f.relative.clone(),
            size: f.size,
            modified: f.modified,
            sha256: hash.clone(),
            object_id: String::new(),
            object_name: String::new(),
        };
        if let Some(old) = cached {
            if controlled(
                control,
                verify_object(
                    &provider,
                    &old.object_id,
                    &entry,
                    job.key_id.as_deref(),
                    &state.root.join("work"),
                ),
            )
            .await
            .is_ok()
            {
                entry.object_id = old.object_id;
                entry.object_name = old.object_name;
            }
        }
        if entry.object_id.is_empty() {
            let cache_id = digest(&format!(
                "{}:{}:{}",
                job.account_id,
                job.key_id.as_deref().unwrap_or("plain"),
                hash
            ));
            if let Ok(old) = state.db.get::<ObjectRecord>("object", &cache_id) {
                if controlled(
                    control,
                    verify_object(
                        &provider,
                        &old.id,
                        &entry,
                        job.key_id.as_deref(),
                        &state.root.join("work"),
                    ),
                )
                .await
                .is_ok()
                {
                    entry.object_id = old.id;
                    entry.object_name = old.name;
                }
            }
            if entry.object_id.is_empty() {
                let pending_id = digest(&format!("{job_id}:{hash}"));
                let name = match state.db.get::<String>("pending", &pending_id) {
                    Ok(n) => n,
                    Err(_) => {
                        let n = format!("{}.cvobj", uuid());
                        state.db.put("pending", &pending_id, &n)?;
                        n
                    }
                };
                let session = digest(&format!("{}:{pending_id}", job.account_id));
                let stage = state.root.join("work").join(format!("{pending_id}.cvenc"));
                let source = if let Some(key) = job.key_id.as_deref() {
                    let f2 = f.clone();
                    let stage2 = stage.clone();
                    let key = key.to_string();
                    let hash2 = hash.clone();
                    tokio::task::spawn_blocking(move || {
                        stage_encrypted(&f2, &key, &stage2, &hash2)
                    })
                    .await??;
                    stage.clone()
                } else {
                    f.source.clone()
                };
                let mut uploaded = None;
                for attempt in 0..4 {
                    match controlled(control, provider.upload(&objects, &name, &source, &session))
                        .await
                    {
                        Ok(id) => {
                            uploaded = Some(id);
                            break;
                        }
                        Err(e) if attempt < 3 && control.load(Ordering::Acquire) != 2 => {
                            let _ = e;
                            let jitter = rand::random::<u64>() % 400;
                            tokio::time::sleep(Duration::from_millis((500u64 << attempt) + jitter))
                                .await;
                        }
                        Err(e) => return Err(e.context("Upload failed")),
                    }
                }
                entry.object_id = uploaded.context("Upload failed")?;
                entry.object_name = name.clone();
                controlled(
                    control,
                    verify_object(
                        &provider,
                        &entry.object_id,
                        &entry,
                        job.key_id.as_deref(),
                        &state.root.join("work"),
                    ),
                )
                .await?;
                state.db.put(
                    "object",
                    &cache_id,
                    &ObjectRecord {
                        id: entry.object_id.clone(),
                        name,
                    },
                )?;
                state.db.remove("pending", &pending_id)?;
                if job.encrypted {
                    let _ = fs::remove_file(stage);
                }
            }
        }
        gate(control).await?;
        ensure!(
            files::unchanged(f)? && files::hash_file(&f.source)? == hash,
            "Source changed during backup: {}",
            f.relative
        );
        state.db.checkpoint(job_id, &f.relative, &hash, &entry)?;
        bytes += f.size;
        entries.push(entry);
    }
    gate(control).await?;
    let provider = Provider::for_account(&job.account_id).await?;
    let id = uuid();
    let created = chrono::Utc::now().to_rfc3339();
    let manifest = Manifest {
        format: 1,
        id: id.clone(),
        job_id: job.id.clone(),
        job_name: job.name.clone(),
        account_id: job.account_id.clone(),
        created: created.clone(),
        key_id: job.key_id.clone(),
        entries,
        skipped: vec![],
        verified: true,
    };
    let raw = serde_json::to_vec_pretty(&manifest)?;
    let data = if let Some(key) = job.key_id.as_deref() {
        crypto::seal_manifest(&raw, key)?
    } else {
        raw
    };
    let manifest_hash = format!("{:x}", Sha256::digest(&data));
    let temp = tempfile::tempdir_in(state.root.join("work"))?;
    let path = temp.path().join("manifest");
    fs::write(&path, &data)?;
    let manifest_id = controlled(
        control,
        provider.upload(
            &manifests,
            &format!("{id}.cvmanifest"),
            &path,
            &digest(&format!("manifest:{id}")),
        ),
    )
    .await?;
    let downloaded = temp.path().join("verified");
    controlled(control, provider.download(&manifest_id, &downloaded)).await?;
    ensure!(
        files::hash_file(&downloaded)? == manifest_hash,
        "Manifest read-back failed"
    );
    if job.encrypted {
        crypto::open_manifest(&fs::read(&downloaded)?)?;
    }
    let snapshot = Snapshot {
        id: id.clone(),
        job_id: job.id.clone(),
        job_name: job.name.clone(),
        account_id: job.account_id.clone(),
        created,
        file_count: manifest.entries.len(),
        bytes,
        skipped: 0,
        manifest_id,
        key_id: job.key_id.clone(),
        manifest_sha256: manifest_hash,
        original_available: true,
    };
    state.db.put("manifest", &id, &manifest)?;
    state.db.put("snapshot", &id, &snapshot)?;
    state.db.put("snapshot_roots", &id, &job.roots)?;
    job.last_run = Some(snapshot.created.clone());
    state.db.put("job", job_id, &job)?;
    state.db.clear_checkpoints(job_id)?;
    notify(Progress {
        job_id: job_id.into(),
        phase: "Complete".into(),
        current: String::new(),
        completed: manifest.entries.len(),
        total: manifest.entries.len(),
        bytes,
    });
    Ok(snapshot)
}
fn mass_change(previous: &[Entry], current: &[LocalFile]) -> Option<String> {
    if previous.len() < 10 {
        return None;
    }
    let current: HashMap<_, _> = current
        .iter()
        .map(|f| (f.relative.to_lowercase(), f))
        .collect();
    let mut missing = 0;
    let mut changed = 0;
    for old in previous {
        match current.get(&old.path.to_lowercase()) {
            None => missing += 1,
            Some(f) if f.size != old.size || f.modified != old.modified => changed += 1,
            _ => {}
        }
    }
    if (missing + changed) * 100 >= previous.len() * 30 {
        Some(format!("{missing} missing and {changed} changed files out of {} in the previous snapshot. Review the source before continuing.",previous.len()))
    } else {
        None
    }
}
pub async fn fetch_manifest(state: &StateData, snapshot: &Snapshot) -> Result<Manifest> {
    let provider = Provider::for_account(&snapshot.account_id).await?;
    let temp = tempfile::tempdir_in(state.root.join("work"))?;
    let path = temp.path().join("manifest");
    provider.download(&snapshot.manifest_id, &path).await?;
    if !snapshot.manifest_sha256.is_empty() {
        ensure!(
            files::hash_file(&path)? == snapshot.manifest_sha256,
            "Remote manifest changed"
        );
    }
    ensure!(
        fs::metadata(&path)?.len() <= 64 * 1024 * 1024,
        "Manifest is too large"
    );
    let bytes = fs::read(path)?;
    let plain = if snapshot.key_id.is_some() {
        crypto::open_manifest(&bytes)?
    } else {
        bytes
    };
    let manifest: Manifest = serde_json::from_slice(&plain)?;
    validate_manifest(&manifest)?;
    ensure!(manifest.id == snapshot.id, "Manifest identity mismatch");
    Ok(manifest)
}
pub fn validate_manifest(m: &Manifest) -> Result<()> {
    ensure!(
        m.format == 1 && m.verified,
        "Unsupported or incomplete manifest"
    );
    ensure!(uuid::Uuid::parse_str(&m.id).is_ok(), "Invalid manifest ID");
    let mut paths = std::collections::HashSet::new();
    for e in &m.entries {
        files::safe_relative(&e.path)?;
        let name = e
            .object_name
            .strip_suffix(".cvobj")
            .context("Invalid backup object name")?;
        ensure!(
            uuid::Uuid::parse_str(name).is_ok(),
            "Invalid backup object name"
        );
        ensure!(
            e.sha256.len() == 64 && e.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid SHA-256"
        );
        ensure!(
            paths.insert(e.path.to_lowercase()),
            "Duplicate restore path"
        );
    }
    Ok(())
}
fn choose_destination(root: &Path, relative: &str, conflict: &str) -> Result<Option<PathBuf>> {
    ensure!(root.is_absolute(), "Choose an absolute restore directory");
    let dest = root.join(files::safe_relative(relative)?);
    files::ensure_no_links(&dest)?;
    if !dest.exists() {
        return Ok(Some(dest));
    }
    match conflict {
        "skip" => Ok(None),
        "keep" => {
            let parent = dest.parent().context("Invalid destination")?;
            let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
            let ext = dest
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| format!(".{s}"))
                .unwrap_or_default();
            for n in 1..10000 {
                let candidate = parent.join(format!("{stem} (restored {n}){ext}"));
                if !candidate.exists() {
                    return Ok(Some(candidate));
                }
            }
            bail!("Too many conflicting files")
        }
        "replace" => {
            ensure!(dest.is_file(), "Destination is not a file");
            Ok(Some(dest))
        }
        _ => bail!("Invalid conflict policy"),
    }
}
pub async fn restore(
    state: &StateData,
    snapshot: &Snapshot,
    selected: &[String],
    destination: &Path,
    conflict: &str,
) -> Result<usize> {
    restore_impl(state, snapshot, selected, Some(destination), conflict).await
}
pub async fn restore_original(
    state: &StateData,
    snapshot: &Snapshot,
    selected: &[String],
    conflict: &str,
) -> Result<usize> {
    restore_impl(state, snapshot, selected, None, conflict).await
}
async fn restore_impl(
    state: &StateData,
    snapshot: &Snapshot,
    selected: &[String],
    destination: Option<&Path>,
    conflict: &str,
) -> Result<usize> {
    let manifest = fetch_manifest(state, snapshot).await?;
    let provider = Provider::for_account(&snapshot.account_id).await?;
    let roots: Option<Vec<String>> = if destination.is_none() {
        Some(
            state
                .db
                .get("snapshot_roots", &snapshot.id)
                .context("Original locations are unavailable for imported snapshots")?,
        )
    } else {
        None
    };
    let mut count = 0;
    for e in manifest
        .entries
        .iter()
        .filter(|e| selected.is_empty() || selected.contains(&e.path))
    {
        let (base, relative) = if let Some(root) = destination {
            (root.to_owned(), e.path.clone())
        } else {
            let path = source_for_roots(roots.as_ref().unwrap(), &e.path)?;
            ensure!(
                !files::protected(&path),
                "Protected locations require an alternative restore folder"
            );
            let parent = path
                .parent()
                .context("Invalid original location")?
                .to_owned();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .context("Invalid original filename")?
                .to_owned();
            (parent, name)
        };
        let Some(dest) = choose_destination(&base, &relative, conflict)? else {
            continue;
        };
        let parent = dest.parent().context("Invalid restore path")?;
        files::ensure_no_links(parent)?;
        fs::create_dir_all(parent)?;
        files::ensure_no_links(parent)?;
        let temp = tempfile::tempdir_in(state.root.join("work"))?;
        let remote = temp.path().join("remote");
        provider.download(&e.object_id, &remote).await?;
        let mut output = tempfile::NamedTempFile::new_in(parent)?;
        if let Some(key_id) = manifest.key_id.as_deref() {
            let key = crypto::load_key(key_id)?;
            crypto::decrypt_stream(fs::File::open(&remote)?, output.as_file_mut(), &key)?;
        } else {
            io::copy(&mut fs::File::open(&remote)?, output.as_file_mut())?;
        }
        output.as_file().sync_all()?;
        let (hash, size) = files::hash_reader(fs::File::open(output.path())?)?;
        ensure!(
            hash == e.sha256 && size == e.size,
            "Restored file failed verification"
        );
        files::ensure_no_links(&dest)?;
        if conflict == "replace" {
            output.persist(&dest).map_err(|e| e.error)?;
        } else {
            output.persist_noclobber(&dest).map_err(|e| e.error)?;
        }
        count += 1;
    }
    state.db.audit("restore.completed", &snapshot.id)?;
    Ok(count)
}
pub fn source_for(job: &Job, relative: &str) -> Result<PathBuf> {
    source_for_roots(&job.roots, relative)
}
fn source_for_roots(roots: &[String], relative: &str) -> Result<PathBuf> {
    files::safe_relative(relative)?;
    let (label, tail) = relative.split_once('/').unwrap_or((relative, ""));
    let index: usize = label
        .split_once('-')
        .context("Invalid source label")?
        .0
        .parse()?;
    let root = PathBuf::from(
        roots
            .get(index.checked_sub(1).context("Invalid source index")?)
            .context("Source root is unavailable")?,
    );
    let expected = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Root")
        .replace([':', '/', '\\'], "_");
    ensure!(
        label == format!("{index}-{expected}"),
        "Source label does not match job"
    );
    if tail.is_empty() {
        Ok(root)
    } else {
        Ok(root.join(files::safe_relative(tail)?))
    }
}
pub async fn cleanup(state: &StateData, snapshot: &Snapshot, paths: &[String]) -> Result<usize> {
    ensure!(!paths.is_empty(), "Select files to recycle");
    let manifest = fetch_manifest(state, snapshot).await?;
    let job: Job = state.db.get("job", &manifest.job_id)?;
    let roots: Vec<String> = state
        .db
        .get("snapshot_roots", &snapshot.id)
        .context("Cleanup is available only for backups created on this computer")?;
    ensure!(
        roots == job.roots,
        "Source directories have changed since this backup"
    );
    if let Some(id) = manifest.key_id.as_deref() {
        let verified: bool = state
            .db
            .get("key_verified", id)
            .context("Export and verify the recovery key before cleanup")?;
        ensure!(verified, "Verify the recovery key before cleanup");
    }
    ensure!(
        job.account_id == snapshot.account_id,
        "Job destination has changed"
    );
    let provider = Provider::for_account(&snapshot.account_id).await?;
    let mut count = 0;
    for path in paths {
        let e = manifest
            .entries
            .iter()
            .find(|e| &e.path == path)
            .context("File is not in the verified manifest")?;
        let source = source_for(&job, path)?;
        ensure!(
            !files::protected(&source),
            "Protected path cannot be recycled"
        );
        files::ensure_no_links(&source)?;
        let meta = fs::symlink_metadata(&source)?;
        ensure!(
            meta.is_file() && meta.len() == e.size && files::modified(&meta)? == e.modified,
            "Local file changed"
        );
        controlled(
            &AtomicU8::new(0),
            verify_object(
                &provider,
                &e.object_id,
                e,
                manifest.key_id.as_deref(),
                &state.root.join("work"),
            ),
        )
        .await?;
        files::ensure_no_links(&source)?;
        ensure!(files::hash_file(&source)? == e.sha256, "Local file changed");
        trash::delete(&source).context("Could not move file to the Recycle Bin")?;
        count += 1;
    }
    state
        .db
        .audit("cleanup.recycled", &format!("{} files", count))?;
    Ok(count)
}
pub async fn discover(state: &StateData, account_id: &str) -> Result<Vec<Snapshot>> {
    let provider = Provider::for_account(account_id).await?;
    let root = provider.folder("root", "CloudVault").await?;
    let folder = provider.folder(&root, "Manifests").await?;
    let items = provider.list(&folder).await?;
    let mut found = Vec::new();
    for item in items
        .into_iter()
        .filter(|i| !i.folder && i.name.ends_with(".cvmanifest"))
    {
        let temp = tempfile::tempdir_in(state.root.join("work"))?;
        let path = temp.path().join("manifest");
        provider.download(&item.id, &path).await?;
        if fs::metadata(&path)?.len() > 64 * 1024 * 1024 {
            continue;
        }
        let bytes = fs::read(&path)?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let key_id = value
            .get("keyId")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let raw = if key_id.is_some() {
            crypto::open_manifest(&bytes)?
        } else {
            bytes
        };
        let m: Manifest = serde_json::from_slice(&raw)?;
        validate_manifest(&m)?;
        let original_available = state
            .db
            .get::<Snapshot>("snapshot", &m.id)
            .map(|s| s.original_available && s.manifest_sha256 == hash)
            .unwrap_or(false);
        let snapshot = Snapshot {
            id: m.id.clone(),
            job_id: m.job_id.clone(),
            job_name: m.job_name.clone(),
            account_id: account_id.into(),
            created: m.created.clone(),
            file_count: m.entries.len(),
            bytes: m.entries.iter().map(|e| e.size).sum(),
            skipped: m.skipped.len(),
            manifest_id: item.id,
            key_id: m.key_id.clone(),
            manifest_sha256: hash,
            original_available,
        };
        state.db.put("manifest", &m.id, &m)?;
        state.db.put("snapshot", &m.id, &snapshot)?;
        found.push(snapshot);
    }
    Ok(found)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mass_changes_require_review() {
        let previous: Vec<Entry> = (0..10)
            .map(|i| Entry {
                path: format!("source/{i}.txt"),
                size: 1,
                modified: 1,
                sha256: "0".repeat(64),
                object_id: "id".into(),
                object_name: String::new(),
            })
            .collect();
        let current: Vec<LocalFile> = (0..10)
            .map(|i| LocalFile {
                source: Default::default(),
                relative: format!("source/{i}.txt"),
                size: if i < 3 { 2 } else { 1 },
                modified: 1,
            })
            .collect();
        assert!(mass_change(&previous, &current).is_some());
        assert!(mass_change(&previous, &current[3..]).is_some());
        assert!(mass_change(
            &previous,
            &current[3..]
                .iter()
                .cloned()
                .map(|mut f| {
                    f.size = 1;
                    f
                })
                .collect::<Vec<_>>()
        )
        .is_some());
    }
    #[test]
    fn restore_conflicts_and_paths() -> Result<()> {
        let t = tempfile::tempdir()?;
        fs::write(t.path().join("a.txt"), b"old")?;
        assert!(choose_destination(t.path(), "../bad", "keep").is_err());
        assert!(choose_destination(t.path(), "a.txt", "skip")?.is_none());
        assert_ne!(
            choose_destination(t.path(), "a.txt", "keep")?.unwrap(),
            t.path().join("a.txt")
        );
        Ok(())
    }
    #[test]
    fn manifest_rejects_duplicate_and_unsafe_paths() {
        let e = Entry {
            path: "../x".into(),
            size: 0,
            modified: 0,
            sha256: "0".repeat(64),
            object_id: "id".into(),
            object_name: format!("{}.cvobj", uuid()),
        };
        let m = Manifest {
            format: 1,
            id: uuid(),
            job_id: uuid(),
            job_name: "test".into(),
            account_id: uuid(),
            created: "".into(),
            key_id: None,
            entries: vec![e],
            skipped: vec![],
            verified: true,
        };
        assert!(validate_manifest(&m).is_err());
    }
}

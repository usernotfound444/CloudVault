use crate::{
    auth::{self, Secret},
    model::{Account, RemoteItem},
};
use anyhow::{bail, Context, Result};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;
mod storage;
use storage::{parse_dav, DAV_QUERY};

const GOOGLE: &str = "https://www.googleapis.com/drive/v3";
const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const CHUNK: usize = 10 * 1024 * 1024;

pub struct Provider {
    pub secret: Secret,
    client: Client,
    account_id: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Session {
    url: String,
    offset: u64,
    #[serde(skip)]
    parts: Vec<String>,
}
fn session_entry(id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("ChandanLabs.CloudVault.Transfers", id)?)
}
fn session_load(id: &str) -> Option<Session> {
    session_entry(id)
        .ok()?
        .get_password()
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}
fn session_save(id: &str, s: &Session) -> Result<()> {
    session_entry(id)?.set_password(&serde_json::to_string(s)?)?;
    Ok(())
}
fn session_clear(id: &str) {
    if let Ok(e) = session_entry(id) {
        let _ = e.delete_credential();
    }
}
fn id_ok(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 512
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-!".contains(&b))
    {
        bail!("Invalid cloud item identifier");
    }
    Ok(())
}
fn path_ok(path: &str) -> Result<()> {
    if path.is_empty() || path.len() > 1024 {
        bail!("Invalid cloud path");
    }
    for p in path.trim_start_matches('/').split('/') {
        if p.is_empty()
            || p == "."
            || p == ".."
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            bail!("Invalid cloud path");
        }
    }
    Ok(())
}
fn token(s: &Secret) -> Result<&str> {
    s.access_token
        .as_deref()
        .context("Reconnect the cloud account")
}
fn value_str(v: &Value, key: &str) -> Result<String> {
    v[key]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("Provider response omitted {key}"))
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn req_err(e: reqwest::Error) -> anyhow::Error {
    e.without_url().into()
}
fn secure_session_url(s: &str, provider: &str) -> Result<()> {
    let u = Url::parse(s)?;
    let h = u.host_str().unwrap_or("").to_ascii_lowercase();
    let ok = match provider {
        "google" => h == "googleapis.com" || h.ends_with(".googleapis.com"),
        "onedrive" => {
            h.ends_with(".1drv.com")
                || h.ends_with(".sharepoint.com")
                || h.ends_with(".onedrive.com")
                || h.ends_with(".live.com")
        }
        _ => false,
    };
    if u.scheme() != "https" || !ok || !u.username().is_empty() || u.password().is_some() {
        bail!("Untrusted upload session address");
    }
    Ok(())
}
impl Provider {
    pub async fn for_account(id: &str) -> Result<Self> {
        Ok(Self {
            secret: auth::valid(id).await?,
            client: auth::client()?,
            account_id: Some(id.into()),
        })
    }
    pub fn new(secret: Secret) -> Result<Self> {
        Ok(Self {
            secret,
            client: auth::client()?,
            account_id: None,
        })
    }
    fn bearer(&self, r: reqwest::RequestBuilder) -> Result<reqwest::RequestBuilder> {
        Ok(r.bearer_auth(token(&self.secret)?))
    }
    pub async fn account(&self, id: &str, label: &str) -> Result<Account> {
        let s = &self.secret;
        let (identity, total, used) = match s.provider.as_str() {
            "google" => {
                let v: Value = auth::checked(
                    self.bearer(self.client.get(format!("{GOOGLE}/about")))?
                        .query(&[("fields", "user,storageQuota")])
                        .send()
                        .await
                        .map_err(req_err)?,
                )
                .await?
                .json()
                .await?;
                (
                    v["user"]["emailAddress"]
                        .as_str()
                        .unwrap_or("Google Drive")
                        .to_string(),
                    number(&v["storageQuota"]["limit"]),
                    number(&v["storageQuota"]["usage"]),
                )
            }
            "onedrive" => {
                let drive: Value = auth::checked(
                    self.bearer(self.client.get(format!("{GRAPH}/me/drive")))?
                        .send()
                        .await
                        .map_err(req_err)?,
                )
                .await?
                .json()
                .await?;
                let user: Value = auth::checked(
                    self.bearer(self.client.get(format!("{GRAPH}/me")))?
                        .send()
                        .await
                        .map_err(req_err)?,
                )
                .await?
                .json()
                .await?;
                (
                    user["mail"]
                        .as_str()
                        .or_else(|| user["userPrincipalName"].as_str())
                        .unwrap_or("OneDrive")
                        .into(),
                    number(&drive["quota"]["total"]),
                    number(&drive["quota"]["used"]),
                )
            }
            "dropbox" => {
                let user: Value = auth::checked(
                    self.bearer(
                        self.client
                            .post("https://api.dropboxapi.com/2/users/get_current_account"),
                    )?
                    .send()
                    .await
                    .map_err(req_err)?,
                )
                .await?
                .json()
                .await?;
                let q: Value = auth::checked(
                    self.bearer(
                        self.client
                            .post("https://api.dropboxapi.com/2/users/get_space_usage"),
                    )?
                    .send()
                    .await
                    .map_err(req_err)?,
                )
                .await?
                .json()
                .await?;
                (
                    user["email"].as_str().unwrap_or("Dropbox").into(),
                    number(&q["allocation"]["allocated"]),
                    number(&q["used"]),
                )
            }
            "webdav" => {
                let base = self.dav_url("")?;
                let response = self
                    .dav_request("PROPFIND", base)?
                    .header("Depth", "0")
                    .body(DAV_QUERY)
                    .send()
                    .await
                    .map_err(req_err)?;
                let body = auth::checked(response)
                    .await?
                    .text()
                    .await
                    .map_err(req_err)?;
                let info = parse_dav(&body)?;
                let used = info.iter().find_map(|i| i.quota_used);
                let available = info.iter().find_map(|i| i.quota_available);
                (
                    s.endpoint.clone().unwrap_or_default(),
                    used.zip(available).map(|(a, b)| a + b),
                    used,
                )
            }
            "s3" => {
                let response = self
                    .s3_request("GET", "", &[("list-type", "2"), ("max-keys", "1")], vec![])
                    .await?;
                auth::checked(response).await?;
                (
                    format!(
                        "{} / {}",
                        s.bucket.as_deref().unwrap_or(""),
                        s.region.as_deref().unwrap_or("")
                    ),
                    None,
                    None,
                )
            }
            _ => bail!("Unsupported provider"),
        };
        Ok(Account {
            id: id.into(),
            provider: s.provider.clone(),
            label: label.into(),
            identity,
            total,
            used,
        })
    }
    pub async fn folder(&self, parent: &str, name: &str) -> Result<String> {
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            bail!("Invalid folder name");
        }
        match self.secret.provider.as_str() {
            "google" => {
                if parent != "root" {
                    id_ok(parent)?;
                }
                let q=format!("name = '{}' and '{}' in parents and mimeType = 'application/vnd.google-apps.folder' and trashed = false",name,parent);
                let v: Value = auth::checked(
                    self.bearer(self.client.get(format!("{GOOGLE}/files")))?
                        .query(&[
                            ("q", q.as_str()),
                            ("fields", "files(id,name)"),
                            ("pageSize", "100"),
                        ])
                        .send()
                        .await
                        .map_err(req_err)?,
                )
                .await?
                .json()
                .await?;
                if let Some(id) = v["files"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|x| x["id"].as_str())
                {
                    return Ok(id.into());
                }
                let v:Value=auth::checked(self.bearer(self.client.post(format!("{GOOGLE}/files")))?.query(&[("fields","id")])
                    .json(&json!({"name":name,"mimeType":"application/vnd.google-apps.folder","parents":[parent]})).send().await.map_err(req_err)?).await?.json().await.map_err(req_err)?;
                value_str(&v, "id")
            }
            "onedrive" => {
                if parent != "root" {
                    id_ok(parent)?;
                }
                let p = if parent == "root" {
                    "root".into()
                } else {
                    format!("items/{parent}")
                };
                let r=self.bearer(self.client.post(format!("{GRAPH}/me/drive/{p}/children")))?
                    .json(&json!({"name":name,"folder":{},"@microsoft.graph.conflictBehavior":"fail"})).send().await.map_err(req_err)?;
                if r.status() == StatusCode::CONFLICT {
                    let v: Value = auth::checked(
                        self.bearer(self.client.get(format!("{GRAPH}/me/drive/{p}:/{name}")))?
                            .send()
                            .await
                            .map_err(req_err)?,
                    )
                    .await?
                    .json()
                    .await?;
                    if v["folder"].is_null() {
                        bail!("A non-folder item has the requested name");
                    }
                    return value_str(&v, "id");
                }
                value_str(
                    &auth::checked(r).await?.json().await.map_err(req_err)?,
                    "id",
                )
            }
            "dropbox" => {
                if !parent.is_empty() && parent != "root" {
                    path_ok(parent)?;
                }
                let path = format!("/{name}");
                let path = if parent == "root" || parent.is_empty() {
                    path
                } else {
                    format!("{}{path}", parent.trim_end_matches('/'))
                };
                let r = self
                    .bearer(
                        self.client
                            .post("https://api.dropboxapi.com/2/files/create_folder_v2"),
                    )?
                    .json(&json!({"path":path,"autorename":false}))
                    .send()
                    .await
                    .map_err(req_err)?;
                if r.status() == StatusCode::CONFLICT {
                    let v: Value = auth::checked(
                        self.bearer(
                            self.client
                                .post("https://api.dropboxapi.com/2/files/get_metadata"),
                        )?
                        .json(&json!({"path":path}))
                        .send()
                        .await
                        .map_err(req_err)?,
                    )
                    .await?
                    .json()
                    .await?;
                    if v[".tag"] != "folder" {
                        bail!("A non-folder item has the requested name");
                    }
                    return Ok(path);
                }
                auth::checked(r).await?;
                Ok(path)
            }
            "webdav" => {
                let path = join_path(parent, name)?;
                let r = self
                    .dav_request("MKCOL", self.dav_url(&path)?)?
                    .send()
                    .await
                    .map_err(req_err)?;
                if r.status() != StatusCode::METHOD_NOT_ALLOWED {
                    auth::checked(r).await?;
                } else {
                    auth::checked(
                        self.dav_request("PROPFIND", self.dav_url(&path)?)?
                            .header("Depth", "0")
                            .body(DAV_QUERY)
                            .send()
                            .await
                            .map_err(req_err)?,
                    )
                    .await?;
                }
                Ok(path)
            }
            "s3" => join_path(parent, name),
            _ => bail!("Unsupported provider"),
        }
    }
    pub async fn upload(
        &self,
        parent: &str,
        name: &str,
        file: &Path,
        session_id: &str,
    ) -> Result<String> {
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            bail!("Invalid object name");
        }
        match self.secret.provider.as_str() {
            "google" | "onedrive" => self.oauth_upload(parent, name, file, session_id).await,
            "dropbox" => self.dropbox_upload(parent, name, file, session_id).await,
            "webdav" => {
                let path = join_path(parent, name)?;
                let f = tokio::fs::File::open(file).await?;
                let len = f.metadata().await?.len();
                let body = reqwest::Body::wrap_stream(futures_util::stream::try_unfold(
                    f,
                    |mut f| async move {
                        let mut b = vec![0; 1024 * 1024];
                        let n = f.read(&mut b).await?;
                        if n == 0 {
                            return Ok::<_, std::io::Error>(None);
                        }
                        b.truncate(n);
                        Ok(Some((b, f)))
                    },
                ));
                let r = self
                    .dav_request("PUT", self.dav_url(&path)?)?
                    .header("If-None-Match", "*")
                    .header("Content-Length", len)
                    .body(body)
                    .send()
                    .await
                    .map_err(req_err)?;
                auth::checked(r).await?;
                Ok(path)
            }
            "s3" => {
                self.s3_upload(&join_path(parent, name)?, file, session_id)
                    .await
            }
            _ => bail!("Unsupported provider"),
        }
    }
    async fn oauth_upload(
        &self,
        parent: &str,
        name: &str,
        file: &Path,
        session_id: &str,
    ) -> Result<String> {
        id_ok(parent)?;
        let provider = self.secret.provider.as_str();
        let mut f = tokio::fs::File::open(file).await?;
        let total = f.metadata().await?.len();
        let mut session = if let Some(s) = session_load(session_id) {
            if secure_session_url(&s.url, provider).is_ok() {
                Some(s)
            } else {
                None
            }
        } else {
            None
        };
        let resumed = session.is_some();
        if total == 0 && provider == "google" {
            let r = self
                .bearer(self.client.post(format!("{GOOGLE}/files")))?
                .query(&[("fields", "id")])
                .json(
                    &json!({"name":name,"parents":[parent],"mimeType":"application/octet-stream"}),
                )
                .send()
                .await
                .map_err(req_err)?;
            return value_str(
                &auth::checked(r).await?.json().await.map_err(req_err)?,
                "id",
            );
        }
        if total == 0 && provider == "onedrive" {
            let r = self
                .bearer(
                    self.client
                        .put(format!("{GRAPH}/me/drive/items/{parent}:/{name}:/content")),
                )?
                .body(Vec::new())
                .send()
                .await
                .map_err(req_err)?;
            return value_str(
                &auth::checked(r).await?.json().await.map_err(req_err)?,
                "id",
            );
        }
        if session.is_none() {
            let r = if provider == "google" {
                self.bearer(
                    self.client
                        .post("https://www.googleapis.com/upload/drive/v3/files"),
                )?
                .query(&[("uploadType", "resumable"), ("fields", "id")])
                .header("X-Upload-Content-Length", total)
                .json(&json!({"name":name,"parents":[parent]}))
                .send()
                .await
                .map_err(req_err)?
            } else {
                self.bearer(self.client.post(format!(
                    "{GRAPH}/me/drive/items/{parent}:/{name}:/createUploadSession"
                )))?
                .json(&json!({"item":{"@microsoft.graph.conflictBehavior":"fail","name":name}}))
                .send()
                .await
                .map_err(req_err)?
            };
            let r = auth::checked(r).await?;
            let url = if provider == "google" {
                r.headers()
                    .get("location")
                    .and_then(|h| h.to_str().ok())
                    .context("Missing upload session")?
                    .to_owned()
            } else {
                value_str(&r.json().await.map_err(req_err)?, "uploadUrl")?
            };
            secure_session_url(&url, provider)?;
            let s = Session {
                url,
                offset: 0,
                parts: vec![],
            };
            session_save(session_id, &s)?;
            session = Some(s);
        }
        let mut s = session.context("Missing session")?;
        if resumed {
            if provider == "google" {
                let r = self
                    .client
                    .put(&s.url)
                    .header("Content-Length", 0)
                    .header("Content-Range", format!("bytes */{total}"))
                    .send()
                    .await
                    .map_err(req_err)?;
                if r.status().is_success() {
                    let id = value_str(&r.json().await.map_err(req_err)?, "id")?;
                    session_clear(session_id);
                    return Ok(id);
                }
                if r.status().as_u16() == 308 {
                    s.offset = range_offset(&r)?;
                } else {
                    session_clear(session_id);
                    bail!("Upload session expired. Retry the backup.");
                }
            } else {
                let r = self.client.get(&s.url).send().await.map_err(req_err)?;
                if !r.status().is_success() {
                    session_clear(session_id);
                    bail!("Upload session expired. Retry the backup.");
                }
                let v: Value = r.json().await.map_err(req_err)?;
                s.offset = v["nextExpectedRanges"][0]
                    .as_str()
                    .and_then(|s| s.split('-').next()?.parse().ok())
                    .unwrap_or(0);
            }
        }
        if s.offset > total {
            session_clear(session_id);
            bail!("Invalid upload offset");
        }
        use tokio::io::AsyncSeekExt;
        f.seek(std::io::SeekFrom::Start(s.offset)).await?;
        loop {
            f.seek(std::io::SeekFrom::Start(s.offset)).await?;
            let n = (total - s.offset).min(CHUNK as u64) as usize;
            let mut data = vec![0; n];
            f.read_exact(&mut data).await?;
            let mut req = self.client.put(&s.url).header("Content-Length", n);
            if n > 0 {
                req = req.header(
                    "Content-Range",
                    format!("bytes {}-{}/{}", s.offset, s.offset + n as u64 - 1, total),
                );
            }
            let r = req.body(data).send().await.map_err(req_err)?;
            if r.status().is_success() && r.status() != StatusCode::ACCEPTED {
                let id = value_str(&r.json().await.map_err(req_err)?, "id")?;
                session_clear(session_id);
                return Ok(id);
            }
            if provider == "google" && r.status().as_u16() == 308 {
                s.offset = range_offset(&r)?;
            } else if provider == "onedrive" && r.status() == StatusCode::ACCEPTED {
                let v: Value = r.json().await.map_err(req_err)?;
                s.offset = v["nextExpectedRanges"][0]
                    .as_str()
                    .and_then(|s| s.split('-').next()?.parse().ok())
                    .context("Missing upload offset")?;
            } else {
                bail!("Upload failed (HTTP {})", r.status());
            }
            if n == 0 || s.offset >= total {
                bail!("Invalid upload progress");
            }
            session_save(session_id, &s)?;
        }
    }
    async fn dropbox_upload(
        &self,
        parent: &str,
        name: &str,
        file: &Path,
        session_id: &str,
    ) -> Result<String> {
        path_ok(parent)?;
        let path = join_path(parent, name)?;
        let mut f = tokio::fs::File::open(file).await?;
        let total = f.metadata().await?.len();
        let mut s = if let Some(s) = session_load(session_id) {
            s
        } else {
            let r = self
                .bearer(
                    self.client
                        .post("https://content.dropboxapi.com/2/files/upload_session/start"),
                )?
                .header("Dropbox-API-Arg", r#"{"close":false}"#)
                .body(Vec::new())
                .send()
                .await
                .map_err(req_err)?;
            let v: Value = auth::checked(r).await?.json().await.map_err(req_err)?;
            let s = Session {
                url: value_str(&v, "session_id")?,
                offset: 0,
                parts: vec![],
            };
            session_save(session_id, &s)?;
            s
        };
        if s.offset > total {
            session_clear(session_id);
            bail!("Invalid upload offset");
        }
        use tokio::io::AsyncSeekExt;
        f.seek(std::io::SeekFrom::Start(s.offset)).await?;
        loop {
            let n = (total - s.offset).min(CHUNK as u64) as usize;
            let mut data = vec![0; n];
            f.read_exact(&mut data).await?;
            let finish = s.offset + n as u64 == total;
            let arg = if finish {
                json!({"cursor":{"session_id":s.url,"offset":s.offset},"commit":{"path":path,"mode":"add","autorename":false}})
            } else {
                json!({"cursor":{"session_id":s.url,"offset":s.offset},"close":false})
            };
            let action = if finish { "finish" } else { "append_v2" };
            let secret = if let Some(id) = &self.account_id {
                auth::valid(id).await?
            } else {
                self.secret.clone()
            };
            let r = self
                .client
                .post(format!(
                    "https://content.dropboxapi.com/2/files/upload_session/{action}"
                ))
                .bearer_auth(token(&secret)?)
                .header("Dropbox-API-Arg", serde_json::to_string(&arg)?)
                .body(data)
                .send()
                .await
                .map_err(req_err)?;
            if !r.status().is_success() {
                session_clear(session_id);
                bail!(
                    "Dropbox upload session failed (HTTP {}). Retry the backup.",
                    r.status()
                );
            }
            if finish {
                session_clear(session_id);
                return Ok(path);
            }
            s.offset += n as u64;
            session_save(session_id, &s)?;
        }
    }
    pub async fn download(&self, id: &str, output: &Path) -> Result<()> {
        let r = match self.secret.provider.as_str() {
            "google" => {
                id_ok(id)?;
                self.bearer(self.client.get(format!("{GOOGLE}/files/{id}")))?
                    .query(&[("alt", "media")])
            }
            "onedrive" => {
                id_ok(id)?;
                self.bearer(
                    self.client
                        .get(format!("{GRAPH}/me/drive/items/{id}/content")),
                )?
            }
            "dropbox" => {
                path_ok(id)?;
                self.bearer(
                    self.client
                        .post("https://content.dropboxapi.com/2/files/download"),
                )?
                .header(
                    "Dropbox-API-Arg",
                    serde_json::to_string(&json!({"path":id}))?,
                )
            }
            "webdav" => {
                path_ok(id)?;
                self.dav_request("GET", self.dav_url(id)?)?
            }
            "s3" => {
                path_ok(id)?;
                return self
                    .save_response(self.s3_request("GET", id, &[], vec![]).await?, output)
                    .await;
            }
            _ => bail!("Unsupported provider"),
        };
        self.save_response(r.send().await.map_err(req_err)?, output)
            .await
    }
    async fn save_response(&self, r: Response, output: &Path) -> Result<()> {
        let mut stream = auth::checked(r).await?.bytes_stream();
        use futures_util::StreamExt;
        let mut f = tokio::fs::File::create(output).await?;
        while let Some(b) = stream.next().await {
            f.write_all(&b.map_err(req_err)?).await?;
        }
        f.sync_all().await?;
        Ok(())
    }
    pub async fn list(&self, parent: &str) -> Result<Vec<RemoteItem>> {
        let mut out = Vec::new();
        match self.secret.provider.as_str() {
            "google" => {
                if parent != "root" {
                    id_ok(parent)?;
                }
                let q = format!("'{}' in parents and trashed = false", parent);
                let mut page = String::new();
                loop {
                    let mut req = self
                        .bearer(self.client.get(format!("{GOOGLE}/files")))?
                        .query(&[
                            ("q", q.as_str()),
                            ("fields", "nextPageToken,files(id,name,mimeType,size)"),
                            ("pageSize", "1000"),
                        ]);
                    if !page.is_empty() {
                        req = req.query(&[("pageToken", &page)]);
                    }
                    let v: Value = auth::checked(req.send().await.map_err(req_err)?)
                        .await?
                        .json()
                        .await?;
                    for i in v["files"].as_array().into_iter().flatten() {
                        out.push(RemoteItem {
                            id: value_str(i, "id")?,
                            name: value_str(i, "name")?,
                            folder: i["mimeType"] == "application/vnd.google-apps.folder",
                            size: number(&i["size"]),
                        });
                    }
                    page = v["nextPageToken"].as_str().unwrap_or("").into();
                    if page.is_empty() {
                        break;
                    }
                }
            }
            "onedrive" => {
                if parent != "root" {
                    id_ok(parent)?;
                }
                let p = if parent == "root" {
                    "root".into()
                } else {
                    format!("items/{parent}")
                };
                let mut next = Some(format!("{GRAPH}/me/drive/{p}/children"));
                while let Some(url) = next.take() {
                    if !url.starts_with("https://graph.microsoft.com/v1.0/") {
                        bail!("Invalid pagination address");
                    }
                    let v: Value = auth::checked(
                        self.bearer(self.client.get(url))?
                            .send()
                            .await
                            .map_err(req_err)?,
                    )
                    .await?
                    .json()
                    .await?;
                    for i in v["value"].as_array().into_iter().flatten() {
                        out.push(RemoteItem {
                            id: value_str(i, "id")?,
                            name: value_str(i, "name")?,
                            folder: !i["folder"].is_null(),
                            size: number(&i["size"]),
                        });
                    }
                    next = v["@odata.nextLink"].as_str().map(str::to_owned);
                }
            }
            "dropbox" => {
                let p = if parent == "root" {
                    ""
                } else {
                    path_ok(parent)?;
                    parent
                };
                let mut r = self
                    .bearer(
                        self.client
                            .post("https://api.dropboxapi.com/2/files/list_folder"),
                    )?
                    .json(&json!({"path":p,"limit":2000}))
                    .send()
                    .await
                    .map_err(req_err)?;
                loop {
                    let v: Value = auth::checked(r).await?.json().await.map_err(req_err)?;
                    for i in v["entries"].as_array().into_iter().flatten() {
                        out.push(RemoteItem {
                            id: value_str(i, "path_lower")?,
                            name: value_str(i, "name")?,
                            folder: i[".tag"] == "folder",
                            size: number(&i["size"]),
                        });
                    }
                    if v["has_more"] != true {
                        break;
                    }
                    r = self
                        .bearer(
                            self.client
                                .post("https://api.dropboxapi.com/2/files/list_folder/continue"),
                        )?
                        .json(&json!({"cursor":value_str(&v,"cursor")?}))
                        .send()
                        .await
                        .map_err(req_err)?;
                }
            }
            "webdav" => return self.dav_list(parent).await,
            "s3" => return self.s3_list(parent).await,
            _ => bail!("Unsupported provider"),
        }
        Ok(out)
    }
}
fn range_offset(r: &Response) -> Result<u64> {
    let Some(h) = r.headers().get("range") else {
        return Ok(0);
    };
    let end = h
        .to_str()?
        .strip_prefix("bytes=0-")
        .context("Invalid upload range")?
        .parse::<u64>()?;
    Ok(end + 1)
}
fn join_path(parent: &str, name: &str) -> Result<String> {
    if parent == "root" || parent.is_empty() {
        return Ok(name.into());
    }
    path_ok(parent)?;
    Ok(format!("{}/{}", parent.trim_end_matches('/'), name))
}

use anyhow::{bail, Context, Result};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use rand::{rngs::OsRng, RngCore};
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;
use zeroize::Zeroizing;

#[derive(Clone, Serialize, Deserialize)]
pub struct Secret {
    pub provider: String,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires: Option<i64>,
    pub endpoint: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
}
impl Secret {
    pub fn blank(provider: &str) -> Self {
        Self {
            provider: provider.into(),
            client_id: None,
            client_secret: None,
            access_token: None,
            refresh_token: None,
            expires: None,
            endpoint: None,
            username: None,
            password: None,
            bucket: None,
            region: None,
        }
    }
}
fn entry(id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("ChandanLabs.CloudVault.Accounts", id)?)
}
#[cfg(not(test))]
pub fn save(id: &str, secret: &Secret) -> Result<()> {
    let data = Zeroizing::new(serde_json::to_string(secret)?);
    entry(id)?.set_password(&data)?;
    Ok(())
}
#[cfg(not(test))]
pub fn load(id: &str) -> Result<Secret> {
    let data = Zeroizing::new(
        entry(id)?
            .get_password()
            .context("Account credentials are unavailable")?,
    );
    Ok(serde_json::from_str(&data)?)
}
#[cfg(not(test))]
pub fn remove(id: &str) -> Result<()> {
    entry(id)?.delete_credential()?;
    Ok(())
}
#[cfg(test)]
fn test_secrets() -> &'static std::sync::Mutex<std::collections::HashMap<String, Secret>> {
    static STORE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Secret>>> =
        std::sync::OnceLock::new();
    STORE.get_or_init(Default::default)
}
#[cfg(test)]
pub fn save(id: &str, secret: &Secret) -> Result<()> {
    test_secrets()
        .lock()
        .unwrap()
        .insert(id.into(), secret.clone());
    Ok(())
}
#[cfg(test)]
pub fn load(id: &str) -> Result<Secret> {
    test_secrets()
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .context("Account credentials are unavailable")
}
#[cfg(test)]
pub fn remove(id: &str) -> Result<()> {
    test_secrets().lock().unwrap().remove(id);
    Ok(())
}
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(180))
        .user_agent("CloudVault/1.0.0")
        .build()?)
}
pub async fn checked(response: Response) -> Result<Response> {
    let status = response.status();
    if !status.is_success() {
        bail!("Cloud request failed (HTTP {status})");
    }
    Ok(response)
}
fn endpoints(provider: &str) -> Result<(&'static str, &'static str, &'static str)> {
    Ok(match provider {
        "google" => (
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://www.googleapis.com/auth/drive.file",
        ),
        "onedrive" => (
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "offline_access User.Read Files.ReadWrite",
        ),
        "dropbox" => (
            "https://www.dropbox.com/oauth2/authorize",
            "https://api.dropboxapi.com/oauth2/token",
            "files.metadata.read files.content.read files.content.write account_info.read",
        ),
        _ => bail!("This provider does not use browser authentication"),
    })
}
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}
fn apply_tokens(s: &mut Secret, t: Tokens) {
    s.access_token = Some(t.access_token);
    if t.refresh_token.is_some() {
        s.refresh_token = t.refresh_token;
    }
    s.expires = t
        .expires_in
        .map(|n| chrono::Utc::now().timestamp() + n - 60);
}
pub async fn authorize(mut secret: Secret) -> Result<Secret> {
    let (auth, token, scope) = endpoints(&secret.provider)?;
    let client_id = secret
        .client_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .context("Enter an OAuth client ID")?;
    let bind = if secret.provider == "dropbox" {
        "127.0.0.1:53682"
    } else {
        "127.0.0.1:0"
    };
    let listener = TcpListener::bind(bind)
        .await
        .context("The OAuth callback port is unavailable")?;
    let host = if secret.provider == "dropbox" || secret.provider == "onedrive" {
        "localhost"
    } else {
        "127.0.0.1"
    };
    let redirect = format!("http://{host}:{}/callback", listener.local_addr()?.port());
    let mut state = [0; 32];
    let mut verifier = [0; 32];
    OsRng.fill_bytes(&mut state);
    OsRng.fill_bytes(&mut verifier);
    let state = URL_SAFE_NO_PAD.encode(state);
    let verifier = Zeroizing::new(URL_SAFE_NO_PAD.encode(verifier));
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse(auth)?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("response_type", "code")
            .append_pair("scope", scope)
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        if secret.provider == "google" {
            q.append_pair("access_type", "offline")
                .append_pair("prompt", "consent");
        }
        if secret.provider == "dropbox" {
            q.append_pair("token_access_type", "offline");
        }
    }
    open::that(url.as_str()).context("Could not open the system browser")?;
    let code=tokio::time::timeout(Duration::from_secs(300),async {
        loop {
            let (mut socket,_)=listener.accept().await?;
            let mut buf=vec![0;8192];
            let n=tokio::time::timeout(Duration::from_secs(5),socket.read(&mut buf)).await??;
            let line=std::str::from_utf8(&buf[..n]).unwrap_or("").lines().next().unwrap_or("");
            let target=line.split_whitespace().nth(1).unwrap_or("");
            let parsed=Url::parse(&format!("http://127.0.0.1{target}"));
            let mut code=None; let mut valid=false; let mut denied=false;
            if let Ok(u)=parsed {
                if u.path()=="/callback" {
                    for (k,v) in u.query_pairs() {
                        match k.as_ref() { "state" => valid=v==state, "code" => code=Some(v.into_owned()), "error" => denied=true, _=>{} }
                    }
                }
            }
            let body=if valid && code.is_some() { "Authorization complete. You can close this window." } else { "Authorization could not be completed." };
            let response=format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
            let _=socket.write_all(response.as_bytes()).await;
            if valid && denied { bail!("Authorization was declined"); }
            if valid { if let Some(c)=code { return Ok::<_,anyhow::Error>(c); } }
        }
    }).await.context("Browser authorization timed out")??;
    let mut form = vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", client_id),
        ("code_verifier", verifier.to_string()),
    ];
    if let Some(s) = &secret.client_secret {
        if !s.is_empty() {
            form.push(("client_secret", s.clone()));
        }
    }
    let response = client()?
        .post(token)
        .form(&form)
        .send()
        .await
        .map_err(|e| e.without_url())?;
    let tokens: Tokens = checked(response).await?.json().await?;
    apply_tokens(&mut secret, tokens);
    if secret.refresh_token.is_none() {
        bail!(
            "The provider did not return a refresh token. Reconnect with offline access enabled."
        );
    }
    Ok(secret)
}
pub async fn valid(id: &str) -> Result<Secret> {
    static REFRESH: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    let _guard = REFRESH.get_or_init(Default::default).lock().await;
    let mut secret = load(id)?;
    if !matches!(secret.provider.as_str(), "google" | "onedrive" | "dropbox") {
        return Ok(secret);
    }
    if secret.expires.unwrap_or(0) > chrono::Utc::now().timestamp() && secret.access_token.is_some()
    {
        return Ok(secret);
    }
    let (_, token, _) = endpoints(&secret.provider)?;
    let mut form = vec![
        ("grant_type", "refresh_token".to_owned()),
        (
            "refresh_token",
            secret
                .refresh_token
                .clone()
                .context("Reconnect this account")?,
        ),
        (
            "client_id",
            secret.client_id.clone().context("Reconnect this account")?,
        ),
    ];
    if let Some(s) = &secret.client_secret {
        if !s.is_empty() {
            form.push(("client_secret", s.clone()));
        }
    }
    let response = client()?
        .post(token)
        .form(&form)
        .send()
        .await
        .map_err(|e| e.without_url())?;
    let tokens: Tokens = checked(response).await?.json().await?;
    apply_tokens(&mut secret, tokens);
    save(id, &secret)?;
    Ok(secret)
}
pub async fn revoke(id: &str) -> Result<()> {
    let s = load(id)?;
    if s.provider == "google" {
        if let Some(token) = s.refresh_token.or(s.access_token) {
            let response = client()?
                .post("https://oauth2.googleapis.com/revoke")
                .form(&[("token", token)])
                .send()
                .await
                .map_err(|e| e.without_url())?;
            checked(response).await?;
        }
    }
    remove(id)
}
pub fn endpoint(value: &str) -> Result<Url> {
    let u = Url::parse(value)?;
    let test_loopback = cfg!(test) && u.scheme() == "http" && u.host_str() == Some("127.0.0.1");
    if (!test_loopback && u.scheme() != "https")
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        bail!("Use an HTTPS endpoint without credentials, query, or fragment");
    }
    Ok(u)
}
pub fn basic_header(user: &str, password: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{user}:{password}")))
}

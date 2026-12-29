use crate::{
    auth::{self, Secret},
    crypto,
    db::Db,
    engine::{self, StateData},
    model::Job,
};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[test]
#[ignore = "Measures synthetic local I/O and encryption"]
fn benchmark_local_io() -> Result<()> {
    use std::io::Write;
    use std::time::Instant;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("sample.bin");
    let mut file = std::fs::File::create(&path)?;
    let block = vec![42; 1024 * 1024];
    for _ in 0..64 {
        file.write_all(&block)?;
    }
    file.sync_all()?;
    drop(file);
    let start = Instant::now();
    let hash = crate::files::hash_file(&path)?;
    let hash_ms = start.elapsed().as_secs_f64() * 1000.0;
    let key = [42u8; 32];
    let encrypted = temp.path().join("sample.cvenc");
    let start = Instant::now();
    crypto::encrypt_file(&path, &encrypted, &key)?;
    let encrypt_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    crypto::decrypt_stream(std::fs::File::open(encrypted)?, std::io::sink(), &key)?;
    let decrypt_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(hash.len(), 64);
    println!(
        "64 MiB synthetic file: SHA-256 {:.1} ms, encrypt {:.1} ms, decrypt {:.1} ms",
        hash_ms, encrypt_ms, decrypt_ms
    );
    Ok(())
}

#[derive(Default)]
struct Dav {
    folders: HashSet<String>,
    files: HashMap<String, Vec<u8>>,
}
async fn request(
    mut socket: TcpStream,
    store: Arc<Mutex<Dav>>,
    fail: Arc<AtomicBool>,
    corrupt: Arc<AtomicBool>,
) -> Result<()> {
    let mut data = Vec::new();
    let mut buf = [0; 8192];
    let header_end = loop {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(i) = data.windows(4).position(|v| v == b"\r\n\r\n") {
            break i + 4;
        }
        anyhow::ensure!(data.len() < 65536, "Header too large");
    };
    let headers = String::from_utf8_lossy(&data[..header_end]).to_string();
    let mut lines = headers.lines();
    let first = lines.next().unwrap_or("");
    let mut words = first.split_whitespace();
    let method = words.next().unwrap_or("");
    let path = words.next().unwrap_or("").trim_end_matches('/').to_string();
    let len: usize = lines
        .filter_map(|s| s.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    anyhow::ensure!(len < 32 * 1024 * 1024, "Body too large");
    while data.len() < header_end + len {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        data.extend_from_slice(&buf[..n]);
    }
    let body = data[header_end..header_end + len].to_vec();
    let (status, content) = {
        let mut dav = store.lock().unwrap();
        match method {
            "MKCOL" => {
                if dav.folders.insert(path.clone()) {
                    (201, vec![])
                } else {
                    (405, vec![])
                }
            }
            "PUT" if fail.swap(false, Ordering::SeqCst) => (503, vec![]),
            "PUT" => {
                dav.files.insert(path, body);
                (201, vec![])
            }
            "GET" => {
                if let Some(b) = dav.files.get(&path) {
                    let mut b = b.clone();
                    if corrupt.load(Ordering::SeqCst) && path.contains("/Backups/") && !b.is_empty()
                    {
                        b[0] ^= 1;
                    }
                    (200, b)
                } else {
                    (404, vec![])
                }
            }
            "PROPFIND" => {
                let mut xml = String::from("<d:multistatus xmlns:d=\"DAV:\">");
                let mut paths = vec![(path.clone(), true, 0usize)];
                if headers.to_ascii_lowercase().contains("depth: 1") {
                    let prefix = format!("{path}/");
                    paths.extend(
                        dav.folders
                            .iter()
                            .filter(|p| p.starts_with(&prefix) && !p[prefix.len()..].contains('/'))
                            .map(|p| (p.clone(), true, 0)),
                    );
                    paths.extend(
                        dav.files
                            .iter()
                            .filter(|(p, _)| {
                                p.starts_with(&prefix) && !p[prefix.len()..].contains('/')
                            })
                            .map(|(p, b)| (p.clone(), false, b.len())),
                    );
                }
                for (p, folder, size) in paths {
                    xml.push_str(&format!("<d:response><d:href>{p}</d:href><d:propstat><d:prop><d:displayname>{}</d:displayname><d:resourcetype>{}</d:resourcetype><d:getcontentlength>{size}</d:getcontentlength></d:prop></d:propstat></d:response>",
                        p.rsplit('/').next().unwrap_or(""),if folder {"<d:collection/>"} else {""}));
                }
                xml.push_str("</d:multistatus>");
                (207, xml.into_bytes())
            }
            _ => (405, vec![]),
        }
    };
    let header = format!(
        "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(&content).await?;
    Ok(())
}
fn state(path: &Path) -> Result<StateData> {
    std::fs::create_dir_all(path.join("work"))?;
    Ok(StateData {
        db: Arc::new(Db::open(&path.join("vault.sqlite"))?),
        root: path.into(),
        controls: Default::default(),
    })
}
#[tokio::test]
async fn verified_backup_retry_discovery_restore_and_tamper() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("http://{}/dav", listener.local_addr()?);
    let store = Arc::new(Mutex::new(Dav::default()));
    let fail = Arc::new(AtomicBool::new(true));
    let corrupt = Arc::new(AtomicBool::new(false));
    let (s, f, c) = (store.clone(), fail.clone(), corrupt.clone());
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let (s, f, c) = (s.clone(), f.clone(), c.clone());
            tokio::spawn(async move {
                let _ = request(socket, s, f, c).await;
            });
        }
    });
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("sample");
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("notes.txt"), b"synthetic notes")?;
    std::fs::write(source.join("empty.txt"), [])?;
    std::fs::write(source.join("large.bin"), vec![42; 1024 * 1024 + 21])?;
    let account = uuid::Uuid::new_v4().to_string();
    let mut secret = Secret::blank("webdav");
    secret.endpoint = Some(endpoint);
    secret.username = Some("test".into());
    secret.password = Some("test".into());
    auth::save(&account, &secret)?;
    let state1 = state(&temp.path().join("first"))?;
    let job = Job {
        id: uuid::Uuid::new_v4().to_string(),
        name: "Synthetic test".into(),
        account_id: account.clone(),
        roots: vec![source.display().to_string()],
        encrypted: true,
        key_id: Some(crypto::create_key()?),
        interval: None,
        ac_only: false,
        last_run: None,
    };
    state1.db.put("job", &job.id, &job)?;
    let first = engine::backup(&state1, &job.id, |_| {}).await?;
    assert_eq!(first.file_count, 3);
    assert!(!fail.load(Ordering::SeqCst));
    let second = engine::backup(&state1, &job.id, |_| {}).await?;
    assert_ne!(first.id, second.id);
    let objects = store
        .lock()
        .unwrap()
        .files
        .keys()
        .filter(|k| k.contains("/Backups/"))
        .count();
    assert_eq!(objects, 3, "unchanged content should be reused");
    let fresh = state(&temp.path().join("fresh"))?;
    let found = engine::discover(&fresh, &account).await?;
    assert_eq!(found.len(), 2);
    let restored = temp.path().join("restored");
    std::fs::create_dir(&restored)?;
    assert_eq!(
        engine::restore(&fresh, &found[0], &[], &restored, "keep").await?,
        3
    );
    assert_eq!(
        engine::restore(&fresh, &found[0], &[], &restored, "skip").await?,
        0
    );
    assert_eq!(
        engine::restore(&fresh, &found[0], &[], &restored, "keep").await?,
        3
    );
    let before = store
        .lock()
        .unwrap()
        .files
        .keys()
        .filter(|k| k.contains("/Manifests/"))
        .count();
    corrupt.store(true, Ordering::SeqCst);
    assert!(engine::backup(&state1, &job.id, |_| {}).await.is_err());
    let after = store
        .lock()
        .unwrap()
        .files
        .keys()
        .filter(|k| k.contains("/Manifests/"))
        .count();
    assert_eq!(
        before, after,
        "failed verification must not commit a manifest"
    );
    let keyfile = temp.path().join("recovery.cvkey");
    let key = job.key_id.as_deref().unwrap();
    crypto::export_key(key, "a long recovery password", &keyfile)?;
    assert!(crypto::import_key(&keyfile, "an incorrect password").is_err());
    assert_eq!(
        crypto::import_key(&keyfile, "a long recovery password")?,
        key
    );
    auth::remove(&account)?;
    server.abort();
    Ok(())
}

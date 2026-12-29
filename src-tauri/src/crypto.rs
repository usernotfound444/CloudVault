use anyhow::{bail, Context, Result};
use argon2::Argon2;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

const CHUNK: usize = 1024 * 1024;
const MAGIC: &[u8; 8] = b"CVENC001";

fn random<const N: usize>() -> [u8; N] {
    let mut v = [0; N];
    OsRng.fill_bytes(&mut v);
    v
}
fn cipher(key: &[u8]) -> Result<XChaCha20Poly1305> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|_| anyhow::anyhow!("Invalid key length"))
}
fn credential(id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("ChandanLabs.CloudVault.Keys", id)?)
}
#[cfg(not(test))]
pub fn create_key() -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let key = Zeroizing::new(random::<32>());
    credential(&id)?.set_password(&B64.encode(*key))?;
    Ok(id)
}
#[cfg(not(test))]
pub fn load_key(id: &str) -> Result<Zeroizing<Vec<u8>>> {
    let encoded = Zeroizing::new(
        credential(id)?
            .get_password()
            .context("Recovery key is unavailable on this computer")?,
    );
    let key = B64.decode(encoded.as_bytes())?;
    if key.len() != 32 {
        bail!("Invalid recovery key");
    }
    Ok(Zeroizing::new(key))
}
#[cfg(test)]
fn test_keys() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>> {
    static STORE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    > = std::sync::OnceLock::new();
    STORE.get_or_init(Default::default)
}
#[cfg(test)]
pub fn create_key() -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    test_keys()
        .lock()
        .unwrap()
        .insert(id.clone(), random::<32>().to_vec());
    Ok(id)
}
#[cfg(test)]
pub fn load_key(id: &str) -> Result<Zeroizing<Vec<u8>>> {
    Ok(Zeroizing::new(
        test_keys()
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .context("Recovery key unavailable")?,
    ))
}
fn seal(key: &[u8], nonce: &[u8], data: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    cipher(key)?
        .encrypt(XNonce::from_slice(nonce), Payload { msg: data, aad })
        .map_err(|_| anyhow::anyhow!("Encryption failed"))
}
fn unseal(key: &[u8], nonce: &[u8], data: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    if nonce.len() != 24 {
        bail!("Invalid nonce");
    }
    cipher(key)?
        .decrypt(XNonce::from_slice(nonce), Payload { msg: data, aad })
        .map_err(|_| anyhow::anyhow!("Authentication failed or the key is incorrect"))
}
pub fn seal_local(key: &[u8], data: &[u8], context: &str) -> Result<String> {
    let nonce = random::<24>();
    let mut out = nonce.to_vec();
    out.extend(seal(key, &nonce, data, context.as_bytes())?);
    Ok(B64.encode(out))
}
pub fn open_local(key: &[u8], data: &str, context: &str) -> Result<Vec<u8>> {
    let bytes = B64.decode(data)?;
    if bytes.len() < 40 {
        bail!("Invalid local record");
    }
    unseal(key, &bytes[..24], &bytes[24..], context.as_bytes())
}
fn chunk_nonce(prefix: &[u8; 16], index: u64) -> [u8; 24] {
    let mut nonce = [0; 24];
    nonce[..16].copy_from_slice(prefix);
    nonce[16..].copy_from_slice(&index.to_be_bytes());
    nonce
}
fn aad(index: u64, final_chunk: bool) -> [u8; 9] {
    let mut a = [0; 9];
    a[..8].copy_from_slice(&index.to_be_bytes());
    a[8] = final_chunk as u8;
    a
}
pub fn encrypt_file(input: &Path, output: &Path, key: &[u8]) -> Result<()> {
    let mut r = File::open(input)?;
    let mut w = File::create(output)?;
    let prefix = random::<16>();
    w.write_all(MAGIC)?;
    w.write_all(&prefix)?;
    let mut buf = Zeroizing::new(vec![0; CHUNK]);
    let mut i = 0u64;
    loop {
        let n = r.read(&mut buf)?;
        let last = n == 0;
        let data = seal(key, &chunk_nonce(&prefix, i), &buf[..n], &aad(i, last))?;
        w.write_all(&(data.len() as u32).to_be_bytes())?;
        w.write_all(&data)?;
        if last {
            break;
        }
        i = i.checked_add(1).context("File too large")?;
    }
    w.sync_all()?;
    Ok(())
}
pub fn decrypt_stream(mut r: impl Read, mut w: impl Write, key: &[u8]) -> Result<()> {
    let mut magic = [0; 8];
    let mut prefix = [0; 16];
    r.read_exact(&mut magic)?;
    r.read_exact(&mut prefix)?;
    if &magic != MAGIC {
        bail!("Invalid encrypted file header");
    }
    for i in 0..u64::MAX {
        let mut len = [0; 4];
        r.read_exact(&mut len)
            .context("Encrypted file is incomplete")?;
        let n = u32::from_be_bytes(len) as usize;
        if !(16..=CHUNK + 16).contains(&n) {
            bail!("Invalid encrypted chunk length");
        }
        let mut data = vec![0; n];
        r.read_exact(&mut data)?;
        let last = n == 16;
        let plain = Zeroizing::new(unseal(key, &chunk_nonce(&prefix, i), &data, &aad(i, last))?);
        if last {
            let mut extra = [0];
            if r.read(&mut extra)? != 0 {
                bail!("Unexpected trailing data");
            }
            return Ok(());
        }
        w.write_all(&plain)?;
    }
    bail!("Too many chunks")
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Envelope {
    version: u32,
    key_id: String,
    nonce: String,
    data: String,
}
pub fn seal_manifest(bytes: &[u8], key_id: &str) -> Result<Vec<u8>> {
    let key = load_key(key_id)?;
    let nonce = random::<24>();
    let data = seal(
        &key,
        &nonce,
        bytes,
        format!("CloudVault manifest v1:{key_id}").as_bytes(),
    )?;
    Ok(serde_json::to_vec(&Envelope {
        version: 1,
        key_id: key_id.into(),
        nonce: B64.encode(nonce),
        data: B64.encode(data),
    })?)
}
pub fn open_manifest(bytes: &[u8]) -> Result<Vec<u8>> {
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    if envelope.version != 1 {
        bail!("Unsupported encrypted manifest version");
    }
    let key = load_key(&envelope.key_id)?;
    unseal(
        &key,
        &B64.decode(envelope.nonce)?,
        &B64.decode(envelope.data)?,
        format!("CloudVault manifest v1:{}", envelope.key_id).as_bytes(),
    )
}
#[derive(Serialize, Deserialize)]
struct Recovery {
    version: u32,
    id: String,
    salt: String,
    nonce: String,
    data: String,
}
fn derive(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    if password.len() < 12 {
        bail!("Use a recovery password of at least 12 characters");
    }
    let mut key = Zeroizing::new([0; 32]);
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(key)
}
pub fn export_key(id: &str, password: &str, path: &Path) -> Result<()> {
    let key = load_key(id)?;
    let salt = random::<16>();
    let nonce = random::<24>();
    let wrapping = derive(password, &salt)?;
    let data = seal(
        &*wrapping,
        &nonce,
        &key,
        format!("CloudVault recovery v1:{id}").as_bytes(),
    )?;
    let record = Recovery {
        version: 1,
        id: id.into(),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce),
        data: B64.encode(data),
    };
    crate::files::write_new(path, &serde_json::to_vec_pretty(&record)?)
}
pub fn import_key(path: &Path, password: &str) -> Result<String> {
    let raw = std::fs::read(path)?;
    if raw.len() > 8192 {
        bail!("Invalid recovery file");
    }
    let r: Recovery = serde_json::from_slice(&raw)?;
    if r.version != 1 || uuid::Uuid::parse_str(&r.id).is_err() {
        bail!("Invalid recovery file");
    }
    let salt = B64.decode(r.salt)?;
    if salt.len() != 16 {
        bail!("Invalid recovery salt");
    }
    let wrapping = derive(password, &salt)?;
    let key = Zeroizing::new(unseal(
        &*wrapping,
        &B64.decode(r.nonce)?,
        &B64.decode(r.data)?,
        format!("CloudVault recovery v1:{}", r.id).as_bytes(),
    )?);
    if key.len() != 32 {
        bail!("Invalid recovery key");
    }
    #[cfg(not(test))]
    credential(&r.id)?.set_password(&B64.encode(&*key))?;
    #[cfg(test)]
    test_keys()
        .lock()
        .unwrap()
        .insert(r.id.clone(), key.to_vec());
    Ok(r.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_roundtrip_and_tamper() -> Result<()> {
        let t = tempfile::tempdir()?;
        let input = t.path().join("in");
        let output = t.path().join("out");
        let data = vec![42; CHUNK + 137];
        std::fs::write(&input, &data)?;
        let key = random::<32>();
        encrypt_file(&input, &output, &key)?;
        let bytes = std::fs::read(&output)?;
        let mut decoded = Vec::new();
        decrypt_stream(&bytes[..], &mut decoded, &key)?;
        assert_eq!(decoded, data);
        let mut tampered = bytes.clone();
        tampered[40] ^= 1;
        assert!(decrypt_stream(&tampered[..], Vec::new(), &key).is_err());
        assert!(decrypt_stream(&bytes[..bytes.len() - 1], Vec::new(), &key).is_err());
        Ok(())
    }
    #[test]
    fn recovery_password_and_authentication() -> Result<()> {
        let salt = random::<16>();
        let nonce = random::<24>();
        let key = derive("a long test password", &salt)?;
        let encrypted = seal(&*key, &nonce, b"secret", b"test")?;
        assert_eq!(unseal(&*key, &nonce, &encrypted, b"test")?, b"secret");
        assert!(unseal(&*key, &nonce, &encrypted, b"wrong").is_err());
        Ok(())
    }
    #[test]
    #[ignore = "Creates a synthetic fixture for the standalone recovery tool"]
    fn write_recovery_fixture() -> Result<()> {
        use sha2::Digest;
        let root = std::path::PathBuf::from(std::env::var("CLOUDVAULT_RECOVERY_FIXTURE")?);
        std::fs::create_dir_all(root.join("objects"))?;
        let key_id = create_key()?;
        let key = load_key(&key_id)?;
        let object_name = format!("{}.cvobj", uuid::Uuid::new_v4());
        let plain = b"Synthetic recovery fixture from Rust.\n";
        std::fs::write(root.join("plain.txt"), plain)?;
        encrypt_file(
            &root.join("plain.txt"),
            &root.join("objects").join(&object_name),
            &key,
        )?;
        let manifest = serde_json::json!({"format":1,"id":uuid::Uuid::new_v4(),"jobId":uuid::Uuid::new_v4(),
            "jobName":"Synthetic","accountId":"test","created":"2026-01-01T00:00:00Z","keyId":key_id,
            "verified":true,"skipped":[],"entries":[{"path":"1-Sample/notes.txt","size":plain.len(),
            "modified":0,"sha256":format!("{:x}",sha2::Sha256::digest(plain)),"objectId":"test","objectName":object_name}]});
        std::fs::write(
            root.join("manifest.cvmanifest"),
            seal_manifest(&serde_json::to_vec(&manifest)?, &key_id)?,
        )?;
        export_key(
            &key_id,
            "synthetic fixture password",
            &root.join("recovery.cvkey"),
        )?;
        Ok(())
    }
}

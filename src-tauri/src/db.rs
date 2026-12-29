use anyhow::{Context, Result};
#[cfg(not(test))]
use base64::{engine::general_purpose::STANDARD as B64, Engine};
#[cfg(not(test))]
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, Connection};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use zeroize::Zeroizing;

pub struct Db {
    path: std::path::PathBuf,
    key: Zeroizing<Vec<u8>>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let key = Self::database_key(path)?;
        let db = Self {
            path: path.to_owned(),
            key,
        };
        let conn = db.conn()?;
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 1 {
            anyhow::bail!("Database was created by a newer CloudVault version");
        }
        if version == 0 {
            conn.execute_batch("BEGIN IMMEDIATE;
              CREATE TABLE IF NOT EXISTS records (kind TEXT NOT NULL, id TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY(kind,id));
              CREATE TABLE IF NOT EXISTS checkpoints (job_id TEXT NOT NULL, path TEXT NOT NULL, hash TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY(job_id,path));
              CREATE TABLE IF NOT EXISTS audit (id INTEGER PRIMARY KEY, created TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
              PRAGMA user_version=1; COMMIT;")?;
        }
        Ok(db)
    }
    fn database_key(path: &Path) -> Result<Zeroizing<Vec<u8>>> {
        let id = format!(
            "{:x}",
            Sha256::digest(path.to_string_lossy().to_lowercase().as_bytes())
        );
        #[cfg(test)]
        {
            return Ok(Zeroizing::new(Sha256::digest(id.as_bytes()).to_vec()));
        }
        #[cfg(not(test))]
        {
            let entry = keyring::Entry::new("ChandanLabs.CloudVault.Database", &id)?;
            let encoded = match entry.get_password() {
                Ok(s) => s,
                Err(keyring::Error::NoEntry) => {
                    let mut key = Zeroizing::new(vec![0; 32]);
                    OsRng.fill_bytes(&mut key);
                    let s = B64.encode(&*key);
                    entry.set_password(&s)?;
                    s
                }
                Err(e) => return Err(e.into()),
            };
            let decoded = B64.decode(encoded)?;
            anyhow::ensure!(decoded.len() == 32, "Invalid database key");
            Ok(Zeroizing::new(decoded))
        }
    }
    fn encode<T: Serialize>(&self, value: &T, context: &str) -> Result<String> {
        crate::crypto::seal_local(&self.key, &serde_json::to_vec(value)?, context)
    }
    fn decode<T: DeserializeOwned>(&self, body: &str, context: &str) -> Result<T> {
        let plain = Zeroizing::new(crate::crypto::open_local(&self.key, body, context)?);
        Ok(serde_json::from_slice(&plain)?)
    }
    fn path_key(path: &str) -> String {
        format!("{:x}", Sha256::digest(path.as_bytes()))
    }
    pub fn conn(&self) -> Result<Connection> {
        let c = Connection::open(&self.path)?;
        c.busy_timeout(std::time::Duration::from_secs(10))?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "foreign_keys", "ON")?;
        Ok(c)
    }
    pub fn put<T: Serialize>(&self, kind: &str, id: &str, value: &T) -> Result<()> {
        self.conn()?.execute("INSERT INTO records(kind,id,body) VALUES(?1,?2,?3) ON CONFLICT(kind,id) DO UPDATE SET body=excluded.body",
            params![kind,id,self.encode(value,&format!("{kind}:{id}"))?])?;
        Ok(())
    }
    pub fn get<T: DeserializeOwned>(&self, kind: &str, id: &str) -> Result<T> {
        let body: String = self
            .conn()?
            .query_row(
                "SELECT body FROM records WHERE kind=?1 AND id=?2",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()?
            .context("Record not found")?;
        self.decode(&body, &format!("{kind}:{id}"))
    }
    pub fn list<T: DeserializeOwned>(&self, kind: &str) -> Result<Vec<T>> {
        let c = self.conn()?;
        let mut s = c.prepare("SELECT id,body FROM records WHERE kind=?1 ORDER BY rowid DESC")?;
        let rows = s.query_map([kind], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.map(|r| {
            let (id, body) = r?;
            self.decode(&body, &format!("{kind}:{id}"))
        })
        .collect()
    }
    pub fn remove(&self, kind: &str, id: &str) -> Result<()> {
        self.conn()?.execute(
            "DELETE FROM records WHERE kind=?1 AND id=?2",
            params![kind, id],
        )?;
        Ok(())
    }
    pub fn checkpoint<T: Serialize>(
        &self,
        job: &str,
        path: &str,
        hash: &str,
        value: &T,
    ) -> Result<()> {
        let path = Self::path_key(path);
        self.conn()?.execute("INSERT INTO checkpoints(job_id,path,hash,body) VALUES(?1,?2,?3,?4) ON CONFLICT(job_id,path) DO UPDATE SET hash=excluded.hash,body=excluded.body",params![job,path,hash,self.encode(value,&format!("checkpoint:{job}:{path}:{hash}"))?])?;
        Ok(())
    }
    pub fn find_checkpoint<T: DeserializeOwned>(
        &self,
        job: &str,
        path: &str,
        hash: &str,
    ) -> Result<Option<T>> {
        let path = Self::path_key(path);
        let value: Option<String> = self
            .conn()?
            .query_row(
                "SELECT body FROM checkpoints WHERE job_id=?1 AND path=?2 AND hash=?3",
                params![job, path, hash],
                |r| r.get(0),
            )
            .optional()?;
        value
            .map(|s| self.decode(&s, &format!("checkpoint:{job}:{path}:{hash}")))
            .transpose()
    }
    pub fn clear_checkpoints(&self, job: &str) -> Result<()> {
        self.conn()?
            .execute("DELETE FROM checkpoints WHERE job_id=?1", [job])?;
        Ok(())
    }
    pub fn audit(&self, action: &str, detail: &str) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO audit(created,action,detail) VALUES(?1,?2,?3)",
            params![chrono::Utc::now().to_rfc3339(), action, detail],
        )?;
        Ok(())
    }
}
use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_records_survive_reopen() -> Result<()> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("vault.db");
        let db = Db::open(&path)?;
        db.put("test", "a", &vec!["hello"])?;
        db.checkpoint("j", "p", "hash", &42)?;
        drop(db);
        let db = Db::open(&path)?;
        assert_eq!(db.get::<Vec<String>>("test", "a")?, ["hello"]);
        assert_eq!(db.find_checkpoint::<i32>("j", "p", "wrong")?, None);
        assert_eq!(db.find_checkpoint::<i32>("j", "p", "hash")?, Some(42));
        db.clear_checkpoints("j")?;
        assert_eq!(db.find_checkpoint::<i32>("j", "p", "hash")?, None);
        Ok(())
    }
}

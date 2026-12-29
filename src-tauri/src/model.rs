use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub identity: String,
    pub total: Option<u64>,
    pub used: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub name: String,
    pub account_id: String,
    pub roots: Vec<String>,
    pub encrypted: bool,
    pub key_id: Option<String>,
    pub interval: Option<String>,
    #[serde(default)]
    pub ac_only: bool,
    pub last_run: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub modified: u64,
    pub sha256: String,
    pub object_id: String,
    #[serde(default)]
    pub object_name: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub id: String,
    pub job_id: String,
    pub job_name: String,
    pub account_id: String,
    pub created: String,
    pub key_id: Option<String>,
    pub entries: Vec<Entry>,
    pub skipped: Vec<String>,
    pub verified: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub job_id: String,
    pub job_name: String,
    pub account_id: String,
    pub created: String,
    pub file_count: usize,
    pub bytes: u64,
    pub skipped: usize,
    pub manifest_id: String,
    pub key_id: Option<String>,
    pub manifest_sha256: String,
    #[serde(default)]
    pub original_available: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ObjectRecord {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RemoteItem {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub job_id: String,
    pub phase: String,
    pub current: String,
    pub completed: usize,
    pub total: usize,
    pub bytes: u64,
}

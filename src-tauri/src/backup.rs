//! ShelfHelper Lite: backups and .csv export are part of ShelfHelper full.
//! Your books are plain files in the data folder: copy that folder to back up.

use rusqlite::Connection;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub path: String,
    pub file_name: String,
    pub bytes: u64,
    pub made_at: String,
}

pub fn folder(data_dir: &Path, chosen: &str) -> PathBuf {
    if chosen.trim().is_empty() { data_dir.join("backups") } else { PathBuf::from(chosen.trim()) }
}

pub fn make(_conn: &Connection, _data_dir: &Path, _dest: &Path) -> Result<BackupInfo, String> {
    Err(crate::license::LOCKED.into())
}

pub fn list(_dest: &Path) -> Vec<BackupInfo> {
    Vec::new()
}

pub fn prune(_dest: &Path, _keep: usize) -> Vec<String> {
    Vec::new()
}

pub fn due(_dest: &Path, _every_days: u32) -> bool {
    false
}

pub fn export_csv(_conn: &Connection, _dest: &Path) -> Result<Vec<PathBuf>, String> {
    Err(crate::license::LOCKED.into())
}

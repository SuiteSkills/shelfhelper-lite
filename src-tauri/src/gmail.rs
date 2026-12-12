//! ShelfHelper Lite: the Gmail watcher is part of ShelfHelper full. In Lite,
//! click Mark as live on a book yourself.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn client_path(data_dir: &Path) -> PathBuf {
    data_dir.join("google-client.json")
}

pub fn install_client(_data_dir: &Path, _src: &Path) -> Result<String, String> {
    Err(crate::license::LOCKED.into())
}

pub fn connected_email() -> Option<String> {
    None
}

pub fn connect(_data_dir: &Path, _expected_email: &str, _open_url: impl Fn(&str) -> Result<(), String>) -> Result<String, String> {
    Err(crate::license::LOCKED.into())
}

pub fn disconnect() {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mail {
    pub id: String,
    pub received_at: String,
    pub subject: String,
    pub from: String,
    pub text: String,
}

pub fn fetch(_data_dir: &Path, _query: &str, _seen: impl Fn(&str) -> bool) -> Result<Vec<Mail>, String> {
    Err(crate::license::LOCKED.into())
}

pub fn classify(_rules: &Value, _subject: &str, _text: &str) -> &'static str {
    "other"
}

pub fn match_book<'a>(_subject: &str, _text: &str, _books: &'a [crate::db::Book]) -> Option<&'a crate::db::Book> {
    None
}

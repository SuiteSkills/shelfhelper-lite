//! ShelfHelper Lite: no license check. This open-source build is always Lite.
//! The full edition (PDF builder, nightly run, Gmail watcher, sales, backups)
//! is a separate download: https://suiteskills.com/shelfhelper

use serde::Serialize;

pub const BUY_URL: &str = "https://suiteskills.com/shelfhelper";
pub const LOCKED: &str = "That's part of ShelfHelper full, a separate download from suiteskills.com/shelfhelper. This open-source build is ShelfHelper Lite.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatus {
    pub edition: String,
    pub state: String,
    pub key: String,
    pub email: String,
    pub last_ok_at: String,
    pub message: String,
    pub buy_url: String,
}

pub fn status() -> LicenseStatus {
    LicenseStatus {
        edition: "lite".into(),
        state: "off".into(),
        key: String::new(),
        email: String::new(),
        last_ok_at: String::new(),
        message: "This is ShelfHelper Lite, the free open-source edition. ShelfHelper full (print-ready PDFs, nightly run, Gmail watcher, sales, backups) is a separate download.".into(),
        buy_url: BUY_URL.into(),
    }
}

pub fn is_full() -> bool {
    false
}

pub fn require_full() -> Result<(), String> {
    Err(LOCKED.into())
}

pub fn activate(_raw_key: &str) -> Result<LicenseStatus, String> {
    Err("License keys are for ShelfHelper full, which is a separate download from suiteskills.com/shelfhelper.".into())
}

pub fn recheck_if_due(_force: bool) -> Option<String> {
    None
}

pub fn remove() {}

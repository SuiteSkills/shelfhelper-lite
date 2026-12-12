//! ShelfHelper Lite has no automatic updater: new versions are published as
//! GitHub releases (or build it yourself from source).

use serde::Serialize;
use tauri::{AppHandle, Runtime};

pub const ENABLED: bool = false;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub available: Option<String>,
    pub notes: String,
    pub checked_at: String,
    pub error: String,
    pub installing: bool,
}

pub fn plugin<R: Runtime>() -> impl tauri::plugin::Plugin<R> {
    tauri::plugin::Builder::<R>::new("lite-updates").build()
}

pub fn status() -> UpdateInfo {
    UpdateInfo {
        current: env!("CARGO_PKG_VERSION").into(),
        error: "ShelfHelper Lite doesn't update itself: new versions are on GitHub (github.com/SuiteSkills/shelfhelper-lite/releases).".into(),
        ..Default::default()
    }
}

pub async fn check(_app: &AppHandle, _now: String) -> (UpdateInfo, Option<String>) {
    (status(), None)
}

pub async fn install(_app: &AppHandle) -> Result<(), String> {
    Err(status().error)
}

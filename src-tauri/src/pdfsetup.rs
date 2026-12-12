//! ShelfHelper Lite: "Set up PDF builder" is part of ShelfHelper full.

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct PdfStatus {
    pub ready: bool,
    pub python: Option<String>,
    pub own_python: bool,
    pub packages: bool,
    pub browser: bool,
    pub installed: String,
}

pub fn status(_data_dir: &Path, _python_path: &str) -> PdfStatus {
    PdfStatus::default()
}

pub fn install(_data_dir: &Path, _progress: &dyn Fn(String)) -> Result<String, String> {
    Err(crate::license::LOCKED.into())
}

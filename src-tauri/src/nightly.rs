//! ShelfHelper Lite: the nightly run (Windows Task Scheduler) is part of
//! ShelfHelper full. In Lite, start jobs with Run now.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NightlyStatus {
    pub installed: bool,
    pub points_here: bool,
    pub next_run: Option<String>,
    pub last_run: Option<String>,
    pub last_result: Option<i64>,
    pub error: Option<String>,
}

pub fn install(_exe: &str, _hhmm: (u32, u32)) -> Result<(), String> {
    Err(crate::license::LOCKED.into())
}

pub fn remove() -> Result<(), String> {
    Ok(())
}

pub fn status(_exe: &str) -> NightlyStatus {
    NightlyStatus::default()
}

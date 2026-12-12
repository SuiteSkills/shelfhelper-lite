//! ShelfHelper Lite: the PDF build job and the specs check are part of
//! ShelfHelper full (suiteskills.com/shelfhelper).

use crate::runner::failed;
use crate::{db, settings::Settings};
use rusqlite::Connection;
use std::path::Path;

pub fn check_specs(_conn: &Connection, _book: &db::Book, _folder: &Path) -> Result<String, String> {
    Err(crate::license::LOCKED.into())
}

pub fn run_build(_conn: &Connection, _job: &db::Job, _settings: &Settings, _data_dir: &Path, _book: &db::Book, _folder: &Path) -> db::JobOutcome {
    failed(crate::license::LOCKED)
}

//! ShelfHelper Lite: KDP sales report import is part of ShelfHelper full.

use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub file_name: String,
    pub rows_new: i64,
    pub rows_seen: i64,
    pub units_new: f64,
    pub sheets: Vec<String>,
    pub matched: Vec<String>,
    pub added: Vec<String>,
    pub months: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookSales {
    pub book_id: i64,
    pub units_last_report: f64,
    pub units_90d: f64,
    pub units_total: f64,
    pub royalty: Vec<String>,
    pub first_sale: String,
    pub last_sale: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastImport {
    pub file_name: String,
    pub imported_at: String,
    pub rows_new: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Month {
    pub month: String,
    pub units: f64,
    pub royalty: Vec<String>,
}

pub fn import(_conn: &mut Connection, _path: &Path, _books_dir: &Path) -> Result<ImportResult, String> {
    Err(crate::license::LOCKED.into())
}

pub fn last_import(_conn: &Connection) -> Result<Option<LastImport>, String> {
    Ok(None)
}

pub fn summaries(_conn: &Connection) -> Result<Vec<BookSales>, String> {
    Ok(Vec::new())
}

pub fn needs_refresh(_stage: &str, _stage_changed_at: &str, _s: Option<&BookSales>) -> bool {
    false
}

pub fn monthly(_conn: &Connection, _book_id: i64) -> Result<Vec<Month>, String> {
    Ok(Vec::new())
}

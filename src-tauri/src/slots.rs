//! KDP's weekly new-title limits ("slot meter").
//!
//! KDP allows a few new titles per format per week: a limit on titles
//! *created* and a separate one on titles *submitted* for the first time
//! (numbers in kdp_rules.json → "weeklyLimits"). The week resets Sunday
//! 00:00 UTC. ShelfHelper can't see KDP, so it counts what it knows: each
//! "Mark as uploaded" is one paperback created + submitted, and the person
//! can log titles they made in KDP some other way.

use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use rusqlite::{params, Connection};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Week {
    pub format: String,
    pub created: i64,
    pub submitted: i64,
    pub created_limit: i64,
    pub submitted_limit: i64,
    /// Start of this KDP week (RFC 3339, UTC).
    pub starts_at: String,
    /// When it resets (RFC 3339, UTC).
    pub resets_at: String,
}

/// Start of the KDP week containing `now`: the last Sunday 00:00 UTC.
pub fn week_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let back = now.weekday().num_days_from_sunday() as i64;
    let day = now.date_naive() - Duration::days(back);
    Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
}

fn limits(rules: &serde_json::Value) -> (i64, i64) {
    let w = &rules["weeklyLimits"];
    (w["created"].as_i64().unwrap_or(2), w["submitted"].as_i64().unwrap_or(2))
}

fn count(conn: &Connection, format: &str, action: &str, since: &DateTime<Utc>) -> Result<i64, String> {
    conn.query_row(
        "SELECT COUNT(*) FROM kdp_titles WHERE format = ?1 AND action = ?2 AND at_utc >= ?3",
        params![format, action, since.to_rfc3339()],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub fn week(conn: &Connection, rules: &serde_json::Value, format: &str, now: DateTime<Utc>) -> Result<Week, String> {
    let start = week_start(now);
    let (created_limit, submitted_limit) = limits(rules);
    Ok(Week {
        format: format.into(),
        created: count(conn, format, "created", &start)?,
        submitted: count(conn, format, "submitted", &start)?,
        created_limit,
        submitted_limit,
        starts_at: start.to_rfc3339(),
        resets_at: (start + Duration::days(7)).to_rfc3339(),
    })
}

fn record(conn: &Connection, format: &str, action: &str, book_id: Option<i64>, note: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO kdp_titles(at_utc, format, action, book_id, note) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![Utc::now().to_rfc3339(), format, action, book_id, note],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn has(conn: &Connection, book_id: i64, action: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT COUNT(*) FROM kdp_titles WHERE book_id = ?1 AND action = ?2",
        params![book_id, action],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .map_err(|e| e.to_string())
}

/// A book was uploaded to KDP (paperback): counts as created and as a first
/// submission, once per book.
pub fn record_upload(conn: &Connection, book_id: i64) -> Result<(), String> {
    if !has(conn, book_id, "created")? {
        record(conn, "paperback", "created", Some(book_id), "Mark as uploaded")?;
    }
    if !has(conn, book_id, "submitted")? {
        record(conn, "paperback", "submitted", Some(book_id), "Mark as uploaded")?;
    }
    Ok(())
}

/// Would uploading this book go over a weekly limit? Returns a warning.
pub fn upload_warning(conn: &Connection, rules: &serde_json::Value, book_id: i64) -> Result<Option<String>, String> {
    let w = week(conn, rules, "paperback", Utc::now())?;
    let new_created = !has(conn, book_id, "created")?;
    let new_submitted = !has(conn, book_id, "submitted")?;
    let mut over = Vec::new();
    if new_created && w.created >= w.created_limit {
        over.push(format!("created {} of {}", w.created, w.created_limit));
    }
    if new_submitted && w.submitted >= w.submitted_limit {
        over.push(format!("submitted {} of {}", w.submitted, w.submitted_limit));
    }
    Ok((!over.is_empty()).then(|| {
        format!(
            "KDP's weekly paperback limit is used up ({}). KDP will probably refuse a new title until the week resets.",
            over.join(", ")
        )
    }))
}

/// Logs a title the person created or submitted in KDP outside ShelfHelper.
pub fn log_manual(conn: &Connection, format: &str, action: &str) -> Result<(), String> {
    if !["ebook", "paperback", "hardcover"].contains(&format) || !["created", "submitted"].contains(&action) {
        return Err("Unknown format or action".into());
    }
    record(conn, format, action, None, "logged by hand")
}

/// Removes the newest hand-logged entry of this week (an undo).
pub fn undo_manual(conn: &Connection, format: &str) -> Result<bool, String> {
    let start = week_start(Utc::now()).to_rfc3339();
    let n = conn
        .execute(
            "DELETE FROM kdp_titles WHERE id = (SELECT id FROM kdp_titles WHERE format = ?1 AND book_id IS NULL AND at_utc >= ?2 ORDER BY id DESC LIMIT 1)",
            params![format, start],
        )
        .map_err(|e| e.to_string())?;
    Ok(n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_starts_sunday_utc() {
        // Saturday 2026-12-12 23:30 UTC → week began Sunday 2026-12-06.
        let sat = Utc.with_ymd_and_hms(2026, 12, 12, 23, 30, 0).unwrap();
        assert_eq!(week_start(sat), Utc.with_ymd_and_hms(2026, 12, 6, 0, 0, 0).unwrap());
        // Sunday 00:00 exactly starts a new week.
        let sun = Utc.with_ymd_and_hms(2026, 12, 13, 0, 0, 0).unwrap();
        assert_eq!(week_start(sun), sun);
    }

    #[test]
    fn counts_uploads_once_and_warns() {
        let dir = std::env::temp_dir().join(format!("sh-slots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let conn = crate::db::open(&dir.join("t.db")).unwrap();
        let books = dir.join("books");
        let a = crate::db::add_book(&conn, "Book A", "", "typed", &books).unwrap();
        let b = crate::db::add_book(&conn, "Book B", "", "typed", &books).unwrap();
        let c = crate::db::add_book(&conn, "Book C", "", "typed", &books).unwrap();
        let rules = serde_json::json!({"weeklyLimits": {"created": 2, "submitted": 2}});
        record_upload(&conn, a.id).unwrap();
        record_upload(&conn, a.id).unwrap(); // same book again: not counted twice
        assert_eq!(week(&conn, &rules, "paperback", Utc::now()).unwrap().submitted, 1);
        assert!(upload_warning(&conn, &rules, b.id).unwrap().is_none());
        record_upload(&conn, b.id).unwrap();
        assert!(upload_warning(&conn, &rules, c.id).unwrap().is_some());
        assert!(upload_warning(&conn, &rules, a.id).unwrap().is_none(), "re-marking a counted book is fine");
        log_manual(&conn, "ebook", "created").unwrap();
        assert_eq!(week(&conn, &rules, "ebook", Utc::now()).unwrap().created, 1);
        assert!(undo_manual(&conn, "ebook").unwrap());
        assert_eq!(week(&conn, &rules, "ebook", Utc::now()).unwrap().created, 0);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

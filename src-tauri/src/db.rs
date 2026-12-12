//! The SQLite database (<home>\ShelfHelper\shelfhelper.db): books, the
//! stage each one is at, and a history of everything that happened to it.
//! Version 2 adds the job queue (research / listing runs) and research results.
//! Sales history arrives in step 4 as a new table.

use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use std::path::Path;

/// Pipeline stages in order: (key stored in the database, label shown).
pub const STAGES: &[(&str, &str)] = &[
    ("inbox", "Inbox"),
    ("researching", "Researching"),
    ("building", "Building"),
    ("ready", "Ready to upload"),
    ("in_review", "In review at KDP"),
    ("live", "Live"),
    ("needs_action", "Rejected / Needs action"),
    ("parked", "Parked"),
];

pub fn stage_label(key: &str) -> &str {
    STAGES.iter().find(|(k, _)| *k == key).map(|(_, l)| *l).unwrap_or(key)
}

fn valid_stage(key: &str) -> bool {
    STAGES.iter().any(|(k, _)| *k == key)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub notes: String,
    pub stage: String,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    pub stage_changed_at: String,
    /// 0–10 from the research job; None until researched.
    pub niche_score: Option<f64>,
    /// "go", "tweak" or "skip" from the research job; empty until researched.
    pub verdict: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub at: String,
    pub kind: String,
    pub detail: String,
}

const SCHEMA_VERSION: i32 = 3;

pub fn open(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let conn = Connection::open(path).map_err(|e| format!("Could not open the database: {e}"))?;
    // The app and the job runner are separate processes sharing this file:
    // wait up to 15 s for the other one instead of failing at once.
    conn.busy_timeout(std::time::Duration::from_secs(15)).map_err(|e| e.to_string())?;
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
        .map_err(|e| e.to_string())?;
    let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if version < 1 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS books(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                slug TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                notes TEXT NOT NULL DEFAULT '',
                stage TEXT NOT NULL DEFAULT 'inbox',
                source TEXT NOT NULL DEFAULT 'typed',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                stage_changed_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS events(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                at TEXT NOT NULL,
                kind TEXT NOT NULL,
                detail TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS events_book ON events(book_id);",
        )
        .map_err(|e| format!("Could not set up the database: {e}"))?;
    }
    if version < 2 {
        conn.execute_batch(
            "ALTER TABLE books ADD COLUMN niche_score REAL;
            ALTER TABLE books ADD COLUMN verdict TEXT NOT NULL DEFAULT '';
            CREATE TABLE IF NOT EXISTS jobs(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                status TEXT NOT NULL,
                trigger TEXT NOT NULL DEFAULT '',
                queued_at TEXT NOT NULL,
                started_at TEXT,
                finished_at TEXT,
                runner_pid INTEGER,
                child_pid INTEGER,
                log_file TEXT NOT NULL DEFAULT '',
                error TEXT NOT NULL DEFAULT '',
                warnings TEXT NOT NULL DEFAULT '',
                cost_usd REAL,
                duration_ms INTEGER
            );
            CREATE INDEX IF NOT EXISTS jobs_book ON jobs(book_id);
            CREATE INDEX IF NOT EXISTS jobs_status ON jobs(status);",
        )
        .map_err(|e| format!("Could not update the database: {e}"))?;
    }
    if version < 3 {
        conn.execute_batch(
            "-- KDP's weekly limits: each new title created / first submitted (any format).
            CREATE TABLE IF NOT EXISTS kdp_titles(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                at_utc TEXT NOT NULL,
                format TEXT NOT NULL,
                action TEXT NOT NULL,
                book_id INTEGER REFERENCES books(id) ON DELETE SET NULL,
                note TEXT NOT NULL DEFAULT ''
            );
            -- Imported KDP sales reports and their rows.
            CREATE TABLE IF NOT EXISTS sales_imports(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_name TEXT NOT NULL,
                imported_at TEXT NOT NULL,
                rows_new INTEGER NOT NULL DEFAULT 0,
                rows_seen INTEGER NOT NULL DEFAULT 0,
                summary TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS sales(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                import_id INTEGER NOT NULL REFERENCES sales_imports(id) ON DELETE CASCADE,
                book_id INTEGER REFERENCES books(id) ON DELETE SET NULL,
                title TEXT NOT NULL,
                asin TEXT NOT NULL DEFAULT '',
                marketplace TEXT NOT NULL DEFAULT '',
                format TEXT NOT NULL DEFAULT '',
                sale_date TEXT NOT NULL,
                units REAL NOT NULL DEFAULT 0,
                royalty REAL NOT NULL DEFAULT 0,
                currency TEXT NOT NULL DEFAULT '',
                row_key TEXT NOT NULL UNIQUE
            );
            CREATE INDEX IF NOT EXISTS sales_book ON sales(book_id);
            -- KDP emails seen by the Gmail watcher (read-only; never changed in Gmail).
            CREATE TABLE IF NOT EXISTS mail(
                msg_id TEXT PRIMARY KEY,
                received_at TEXT NOT NULL,
                subject TEXT NOT NULL DEFAULT '',
                sender TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL DEFAULT '',
                book_id INTEGER REFERENCES books(id) ON DELETE SET NULL,
                action TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS mail_book ON mail(book_id);",
        )
        .map_err(|e| format!("Could not update the database: {e}"))?;
    }
    if version < SCHEMA_VERSION {
        conn.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(|e| e.to_string())?;
    }
    Ok(conn)
}

pub fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn row_to_book(r: &Row) -> rusqlite::Result<Book> {
    Ok(Book {
        id: r.get(0)?,
        slug: r.get(1)?,
        title: r.get(2)?,
        notes: r.get(3)?,
        stage: r.get(4)?,
        source: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
        stage_changed_at: r.get(8)?,
        niche_score: r.get(9)?,
        verdict: r.get(10)?,
    })
}

const COLS: &str =
    "id, slug, title, notes, stage, source, created_at, updated_at, stage_changed_at, niche_score, verdict";

pub fn list_books(conn: &Connection) -> Result<Vec<Book>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLS} FROM books ORDER BY stage_changed_at DESC, id DESC"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], row_to_book).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn get_book(conn: &Connection, id: i64) -> Result<Book, String> {
    conn.query_row(&format!("SELECT {COLS} FROM books WHERE id = ?1"), [id], row_to_book)
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "That book no longer exists.".into())
}

pub fn events(conn: &Connection, id: i64) -> Result<Vec<Event>, String> {
    let mut stmt = conn
        .prepare("SELECT at, kind, detail FROM events WHERE book_id = ?1 ORDER BY id DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([id], |r| Ok(Event { at: r.get(0)?, kind: r.get(1)?, detail: r.get(2)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn log_event(conn: &Connection, id: i64, kind: &str, detail: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO events(book_id, at, kind, detail) VALUES (?1, ?2, ?3, ?4)",
        params![id, now(), kind, detail],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Turns a title into a folder-safe name: "Daily Gut Health Log" → "daily-gut-health-log".
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(60).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "book".into() } else { out }
}

fn unique_slug(conn: &Connection, base: &str, books_dir: &Path) -> Result<String, String> {
    let mut n = 1;
    loop {
        let candidate = if n == 1 { base.to_string() } else { format!("{base}-{n}") };
        let taken: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM books WHERE slug = ?1)", [&candidate], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        // Also skip folders left behind by deleted books, so old files are never mixed in.
        if !taken && !books_dir.join(&candidate).exists() {
            return Ok(candidate);
        }
        n += 1;
    }
}

pub fn clean_title(title: &str) -> Result<String, String> {
    let t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err("Type an idea first.".into());
    }
    Ok(t.chars().take(200).collect())
}

/// Adds a new idea to the Inbox and creates its build folder with an idea.md.
pub fn add_book(conn: &Connection, title: &str, notes: &str, source: &str, books_dir: &Path) -> Result<Book, String> {
    let title = clean_title(title)?;
    let notes: String = notes.trim().chars().take(20_000).collect();
    let slug = unique_slug(conn, &slugify(&title), books_dir)?;
    let folder = books_dir.join(&slug);
    std::fs::create_dir_all(&folder).map_err(|e| format!("Could not create the build folder: {e}"))?;
    let idea = if notes.is_empty() { format!("# {title}\n") } else { format!("# {title}\n\n{notes}\n") };
    std::fs::write(folder.join("idea.md"), idea).map_err(|e| e.to_string())?;

    let t = now();
    conn.execute(
        "INSERT INTO books(slug, title, notes, stage, source, created_at, updated_at, stage_changed_at)
         VALUES (?1, ?2, ?3, 'inbox', ?4, ?5, ?5, ?5)",
        params![slug, title, notes, source, t],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    log_event(conn, id, "created", &format!("Added ({source})"))?;
    get_book(conn, id)
}

pub fn set_stage(conn: &Connection, id: i64, stage: &str) -> Result<Book, String> {
    if !valid_stage(stage) {
        return Err(format!("Unknown stage: {stage}"));
    }
    let book = get_book(conn, id)?;
    if book.stage == stage {
        return Ok(book);
    }
    let t = now();
    conn.execute(
        "UPDATE books SET stage = ?1, updated_at = ?2, stage_changed_at = ?2 WHERE id = ?3",
        params![stage, t, id],
    )
    .map_err(|e| e.to_string())?;
    log_event(conn, id, "stage", &format!("{} → {}", stage_label(&book.stage), stage_label(stage)))?;
    get_book(conn, id)
}

pub fn update_text(conn: &Connection, id: i64, title: &str, notes: &str) -> Result<Book, String> {
    let title = clean_title(title)?;
    let notes: String = notes.trim().chars().take(20_000).collect();
    let before = get_book(conn, id)?;
    if before.title == title && before.notes == notes {
        return Ok(before);
    }
    conn.execute(
        "UPDATE books SET title = ?1, notes = ?2, updated_at = ?3 WHERE id = ?4",
        params![title, notes, now(), id],
    )
    .map_err(|e| e.to_string())?;
    let what = if before.title != title { format!("Renamed from \"{}\"", before.title) } else { "Notes edited".into() };
    log_event(conn, id, "edited", &what)?;
    get_book(conn, id)
}

/// Removes the book from the database. Its build folder is left on disk.
pub fn delete_book(conn: &Connection, id: i64) -> Result<Book, String> {
    let book = get_book(conn, id)?;
    conn.execute("DELETE FROM books WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    Ok(book)
}

// ---------- job queue ----------

/// Job kinds ShelfHelper runs, in pipeline order. (Step 3 adds specs, interior, cover.)
pub const JOB_KINDS: &[(&str, &str)] = &[
    ("research", "Research"),
    ("specs", "Outline & specs"),
    ("build", "Interior & cover PDFs"),
    ("listing", "Listing copy"),
];

/// Jobs ShelfHelper runs itself (no Claude call, a few seconds each).
pub fn is_local_job(kind: &str) -> bool {
    kind == "build"
}

pub fn job_label(kind: &str) -> &str {
    JOB_KINDS.iter().find(|(k, _)| *k == kind).map(|(_, l)| *l).unwrap_or(kind)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: i64,
    pub book_id: i64,
    pub kind: String,
    /// queued, running, done, failed or cancelled
    pub status: String,
    pub trigger: String,
    pub queued_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub runner_pid: Option<i64>,
    pub child_pid: Option<i64>,
    pub log_file: String,
    pub error: String,
    pub warnings: String,
    pub cost_usd: Option<f64>,
    pub duration_ms: Option<i64>,
}

const JOB_COLS: &str = "id, book_id, kind, status, trigger, queued_at, started_at, finished_at, runner_pid, \
     child_pid, log_file, error, warnings, cost_usd, duration_ms";

fn row_to_job(r: &Row) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        book_id: r.get(1)?,
        kind: r.get(2)?,
        status: r.get(3)?,
        trigger: r.get(4)?,
        queued_at: r.get(5)?,
        started_at: r.get(6)?,
        finished_at: r.get(7)?,
        runner_pid: r.get(8)?,
        child_pid: r.get(9)?,
        log_file: r.get(10)?,
        error: r.get(11)?,
        warnings: r.get(12)?,
        cost_usd: r.get(13)?,
        duration_ms: r.get(14)?,
    })
}

fn query_jobs(conn: &Connection, where_sql: &str, p: impl rusqlite::Params) -> Result<Vec<Job>, String> {
    let mut stmt = conn.prepare(&format!("SELECT {JOB_COLS} FROM jobs {where_sql}")).map_err(|e| e.to_string())?;
    let rows = stmt.query_map(p, row_to_job).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn get_job(conn: &Connection, id: i64) -> Result<Job, String> {
    query_jobs(conn, "WHERE id = ?1", [id])?.pop().ok_or_else(|| "That job no longer exists.".into())
}

/// The newest job of each kind for every book (what the cards show).
pub fn latest_jobs(conn: &Connection) -> Result<Vec<Job>, String> {
    query_jobs(conn, "WHERE id IN (SELECT MAX(id) FROM jobs GROUP BY book_id, kind)", [])
}

pub fn jobs_for_book(conn: &Connection, book_id: i64) -> Result<Vec<Job>, String> {
    query_jobs(conn, "WHERE book_id = ?1 ORDER BY id DESC LIMIT 30", [book_id])
}

pub fn running_jobs(conn: &Connection) -> Result<Vec<Job>, String> {
    query_jobs(conn, "WHERE status = 'running' ORDER BY id", [])
}

pub fn count_queued(conn: &Connection) -> Result<i64, String> {
    conn.query_row("SELECT COUNT(*) FROM jobs WHERE status = 'queued'", [], |r| r.get(0)).map_err(|e| e.to_string())
}

/// Has this book a job of this kind that's waiting, running or finished well?
pub fn has_job(conn: &Connection, book_id: i64, kind: &str, statuses: &[&str]) -> Result<bool, String> {
    let list = statuses.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(",");
    conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM jobs WHERE book_id = ?1 AND kind = ?2 AND status IN ({list}))"),
        params![book_id, kind],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

/// Adds a job to the queue, unless the same job is already waiting or running
/// (then that one is returned).
pub fn queue_job(conn: &Connection, book_id: i64, kind: &str, trigger: &str) -> Result<Job, String> {
    if !JOB_KINDS.iter().any(|(k, _)| *k == kind) {
        return Err(format!("Unknown job: {kind}"));
    }
    get_book(conn, book_id)?;
    let existing = query_jobs(
        conn,
        "WHERE book_id = ?1 AND kind = ?2 AND status IN ('queued','running') ORDER BY id DESC",
        params![book_id, kind],
    )?;
    if let Some(job) = existing.into_iter().next() {
        return Ok(job);
    }
    conn.execute(
        "INSERT INTO jobs(book_id, kind, status, trigger, queued_at) VALUES (?1, ?2, 'queued', ?3, ?4)",
        params![book_id, kind, trigger, now()],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    log_event(conn, book_id, "job", &format!("{} queued ({trigger})", job_label(kind)))?;
    get_job(conn, id)
}

/// Takes the next waiting job (or the given one) and marks it running, in one
/// step so two runners can never take the same job.
pub fn claim_job(conn: &mut Connection, only: Option<i64>, runner_pid: u32) -> Result<Option<Job>, String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let id: Option<i64> = match only {
        Some(id) => tx
            .query_row("SELECT id FROM jobs WHERE id = ?1 AND status = 'queued'", [id], |r| r.get(0))
            .optional(),
        None => tx
            .query_row("SELECT id FROM jobs WHERE status = 'queued' ORDER BY id LIMIT 1", [], |r| r.get(0))
            .optional(),
    }
    .map_err(|e| e.to_string())?;
    let Some(id) = id else { return Ok(None) };
    tx.execute(
        "UPDATE jobs SET status = 'running', started_at = ?1, runner_pid = ?2, error = '', warnings = '' WHERE id = ?3",
        params![now(), runner_pid, id],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    get_job(conn, id).map(Some)
}

pub fn set_job_child(conn: &Connection, id: i64, child_pid: u32, log_file: &str) -> Result<(), String> {
    conn.execute("UPDATE jobs SET child_pid = ?1, log_file = ?2 WHERE id = ?3", params![child_pid, log_file, id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub struct JobOutcome {
    pub status: &'static str,
    pub error: String,
    pub warnings: String,
    pub cost_usd: Option<f64>,
    pub duration_ms: Option<i64>,
}

/// Records how a job ended. A job cancelled while running stays "cancelled".
pub fn finish_job(conn: &Connection, id: i64, o: &JobOutcome) -> Result<(), String> {
    let job = get_job(conn, id)?;
    let status = if job.status == "cancelled" { "cancelled" } else { o.status };
    conn.execute(
        "UPDATE jobs SET status = ?1, finished_at = ?2, error = ?3, warnings = ?4, cost_usd = ?5, duration_ms = ?6
         WHERE id = ?7",
        params![status, now(), o.error, o.warnings, o.cost_usd, o.duration_ms, id],
    )
    .map_err(|e| e.to_string())?;
    let what = match status {
        "done" if o.warnings.is_empty() => "finished".to_string(),
        "done" => "finished with warnings".to_string(),
        "cancelled" => "cancelled".to_string(),
        _ => format!("failed: {}", o.error.lines().next().unwrap_or("")),
    };
    log_event(conn, job.book_id, "job", &format!("{} {what}", job_label(&job.kind)))
}

/// Cancels a waiting or running job. Returns the process to stop, if it was running.
pub fn cancel_job(conn: &Connection, id: i64) -> Result<Option<i64>, String> {
    let job = get_job(conn, id)?;
    if job.status != "queued" && job.status != "running" {
        return Err("Only a waiting or running job can be cancelled.".into());
    }
    conn.execute("UPDATE jobs SET status = 'cancelled', finished_at = ?1 WHERE id = ?2", params![now(), id])
        .map_err(|e| e.to_string())?;
    log_event(conn, job.book_id, "job", &format!("{} cancelled", job_label(&job.kind)))?;
    Ok(if job.status == "running" { job.child_pid } else { None })
}

/// Marks "running" jobs whose runner process is gone as failed (PC restarted,
/// app killed…). `alive` says whether a process id is still running.
pub fn reap_stale(conn: &Connection, alive: impl Fn(u32) -> bool) -> Result<usize, String> {
    let mut n = 0;
    for job in running_jobs(conn)? {
        let gone = job.runner_pid.map(|p| !alive(p as u32)).unwrap_or(true);
        if gone {
            finish_job(
                conn,
                job.id,
                &JobOutcome {
                    status: "failed",
                    error: "The job runner stopped before this job finished (PC restarted or the run was killed). Run it again.".into(),
                    warnings: String::new(),
                    cost_usd: None,
                    duration_ms: None,
                },
            )?;
            n += 1;
        }
    }
    Ok(n)
}

pub fn set_research_result(conn: &Connection, book_id: i64, score: Option<f64>, verdict: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE books SET niche_score = ?1, verdict = ?2, updated_at = ?3 WHERE id = ?4",
        params![score, verdict, now(), book_id],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Daily Gut Health Log"), "daily-gut-health-log");
        assert_eq!(slugify("  Retro PC game log book!! "), "retro-pc-game-log-book");
        assert_eq!(slugify("¿¿??"), "book");
    }

    #[test]
    fn add_move_delete() {
        let dir = std::env::temp_dir().join(format!("shelfhelper-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let conn = open(&dir.join("t.db")).unwrap();
        let books = dir.join("books");
        let a = add_book(&conn, "Hiking log", "for retirees", "typed", &books).unwrap();
        let b = add_book(&conn, "Hiking   log", "", "typed", &books).unwrap();
        assert_eq!(a.slug, "hiking-log");
        assert_eq!(b.slug, "hiking-log-2");
        assert!(books.join("hiking-log/idea.md").is_file());
        let a = set_stage(&conn, a.id, "researching").unwrap();
        assert_eq!(a.stage, "researching");
        assert!(set_stage(&conn, a.id, "nope").is_err());
        assert_eq!(events(&conn, a.id).unwrap().len(), 2);
        delete_book(&conn, a.id).unwrap();
        // The deleted book's folder stays, so a new book with that title gets a fresh slug.
        let c = add_book(&conn, "Hiking log", "", "typed", &books).unwrap();
        assert_eq!(c.slug, "hiking-log-3");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn job_queue() {
        let dir = std::env::temp_dir().join(format!("shelfhelper-jobs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut conn = open(&dir.join("t.db")).unwrap();
        let b = add_book(&conn, "Gut log", "", "typed", &dir.join("books")).unwrap();
        let j1 = queue_job(&conn, b.id, "research", "auto").unwrap();
        let j2 = queue_job(&conn, b.id, "research", "again").unwrap();
        assert_eq!(j1.id, j2.id, "no duplicate while one is waiting");
        assert!(queue_job(&conn, b.id, "nope", "x").is_err());
        let claimed = claim_job(&mut conn, None, 1234).unwrap().unwrap();
        assert_eq!(claimed.status, "running");
        assert!(claim_job(&mut conn, None, 1234).unwrap().is_none());
        // Runner 1234 is "dead": the job is failed, not left running forever.
        assert_eq!(reap_stale(&conn, |_| false).unwrap(), 1);
        assert_eq!(get_job(&conn, claimed.id).unwrap().status, "failed");
        let j3 = queue_job(&conn, b.id, "research", "retry").unwrap();
        assert_ne!(j3.id, j1.id);
        assert_eq!(cancel_job(&conn, j3.id).unwrap(), None);
        assert!(cancel_job(&conn, j3.id).is_err());
        assert_eq!(latest_jobs(&conn).unwrap().len(), 1);
        set_research_result(&conn, b.id, Some(7.4), "go").unwrap();
        let b = get_book(&conn, b.id).unwrap();
        assert_eq!((b.niche_score, b.verdict.as_str()), (Some(7.4), "go"));
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

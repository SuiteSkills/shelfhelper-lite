//! App wiring: the commands the windows can call, the tray icon, docking,
//! the detail window, and the Inbox folder watcher. The real work lives in:
//! - `db`        SQLite: books, stages, history
//! - `inbox`     dropped .txt ideas
//! - `settings`  settings.json in the data folder
//! - `runner`    the headless job runner (`--run-queue`) that calls `claude -p`
//! - `prompts`   job prompt templates and kdp_rules.json
//! - `nightly`   the Windows Task Scheduler task for the 3 AM run
//! - `platform/` everything that differs between Windows, Mac and Linux
//! - `slots`     KDP's weekly new-title limits (the slot meter)
//! - `sales`     KDP sales report (.xlsx) import and history
//! - `gmail`     the read-only Gmail watcher; `cred` Windows Credential Manager
//! - `backup`    backup .zip files and .csv export
//!
//! ShelfHelper prepares books; it never logs into KDP or uploads anything.

mod backup;
mod build_job;
mod cred;
mod db;
mod gmail;
mod inbox;
mod kdpfill;
mod license;
mod nightly;
mod platform;
mod prompts;
mod reviews;
mod runner;
mod sales;
mod pdfsetup;
mod settings;
mod setup;
mod slots;
mod specs_prompt;
mod spell;
mod tools;
mod updates;

/// `shelfhelper.exe --run-queue [--job N]`: run waiting jobs without a window.
pub fn run_queue_cli(args: &[String]) -> i32 {
    runner::run_cli(args)
}

use chrono::{Datelike, Duration as ChronoDuration, Local, Utc};
use rusqlite::Connection;
use serde::Serialize;
use settings::{Settings, STRIP_WIDTH};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

struct AppState {
    db: Mutex<Connection>,
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    data_dir: PathBuf,
    /// The book the detail window shows.
    detail_id: Mutex<Option<i64>>,
    /// Last read state of the nightly Task Scheduler task (reading it takes a second).
    nightly: Mutex<nightly::NightlyStatus>,
    /// The Gmail watcher's last result (also kept in gmail-state.json).
    gmail: Mutex<GmailStatus>,
    /// "Set up PDF builder" progress.
    pdf_setup: Mutex<PdfSetupProgress>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct PdfSetupProgress {
    running: bool,
    step: String,
    error: String,
    /// What was installed, after a successful setup.
    finished: String,
}

impl AppState {
    fn books_dir(&self) -> PathBuf {
        self.data_dir.join("books")
    }
    fn inbox_dir(&self) -> PathBuf {
        self.data_dir.join("Inbox")
    }
    fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
}

/// Appends one line to logs\app.log.
fn log_line(state: &AppState, msg: &str) {
    let dir = state.logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("app.log")) {
        let _ = writeln!(f, "{}  {msg}", Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Tells every window the book list changed.
fn changed(app: &AppHandle) {
    let _ = app.emit("books-changed", ());
}

// ---------- data for the windows ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StageInfo {
    key: &'static str,
    label: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    stages: Vec<StageInfo>,
    books: Vec<db::Book>,
    inbox_dir: String,
    collapsed: bool,
    docked: bool,
    /// When KDP's weekly title limit resets: next Sunday 00:00 UTC (RFC 3339).
    week_resets_at: String,
    /// The newest job of each kind per book.
    jobs: Vec<db::Job>,
    queued: i64,
    nightly: nightly::NightlyStatus,
    nightly_time: String,
    /// This KDP week per format (paperback first).
    slots: Vec<slots::Week>,
    /// Sales per book from imported reports.
    sales: Vec<sales::BookSales>,
    /// "full" or "lite" (license).
    edition: String,
    /// Live books with no sales in 90 days.
    refresh: Vec<i64>,
    last_import: Option<sales::LastImport>,
    gmail: GmailStatus,
    /// The newest KDP email per book.
    mail: Vec<MailNote>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct MailNote {
    book_id: i64,
    subject: String,
    kind: String,
    received_at: String,
}

#[derive(Serialize, serde::Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
struct GmailStatus {
    /// The connected address (from Credential Manager), if any.
    #[serde(skip_deserializing)]
    email: Option<String>,
    /// The address settings.json says to watch.
    #[serde(skip_deserializing)]
    watch: String,
    /// google-client.json is in place.
    #[serde(skip_deserializing)]
    has_client: bool,
    #[serde(skip_deserializing)]
    checking: bool,
    /// Last finished check (local "YYYY-MM-DD HH:MM:SS") and its UTC epoch.
    last_check: String,
    last_check_epoch: Option<i64>,
    last_result: String,
    error: String,
}

fn stages() -> Vec<StageInfo> {
    db::STAGES.iter().map(|(key, label)| StageInfo { key, label }).collect()
}

fn next_weekly_reset() -> String {
    let now = Utc::now();
    let mut days = (7 - now.weekday().num_days_from_sunday()) % 7;
    if days == 0 {
        days = 7; // it's Sunday (UTC) already: the next reset is a week away
    }
    let date = now.date_naive() + ChronoDuration::days(days as i64);
    date.and_hms_opt(0, 0, 0).unwrap().and_utc().to_rfc3339()
}

#[tauri::command]
fn get_overview(state: State<AppState>) -> Result<Overview, String> {
    let conn = state.db.lock().unwrap();
    // A job whose runner died (PC restarted…) would otherwise show "running" forever.
    db::reap_stale(&conn, platform::process_alive)?;
    let books = db::list_books(&conn)?;
    let jobs = db::latest_jobs(&conn)?;
    let queued = db::count_queued(&conn)?;
    let rules = prompts::load_rules(&state.data_dir);
    let now = Utc::now();
    let slots = ["paperback", "ebook", "hardcover"].iter().map(|f| slots::week(&conn, &rules, f, now)).collect::<Result<Vec<_>, _>>()?;
    let sales = sales::summaries(&conn)?;
    let refresh = books
        .iter()
        .filter(|b| sales::needs_refresh(&b.stage, &b.stage_changed_at, sales.iter().find(|s| s.book_id == b.id)))
        .map(|b| b.id)
        .collect();
    let last_import = sales::last_import(&conn)?;
    let mail = latest_mail(&conn)?;
    drop(conn);
    let s = state.settings.lock().unwrap().clone();
    Ok(Overview {
        stages: stages(),
        books,
        inbox_dir: state.inbox_dir().display().to_string(),
        collapsed: s.collapsed,
        docked: s.docked,
        week_resets_at: next_weekly_reset(),
        jobs,
        queued,
        nightly: state.nightly.lock().unwrap().clone(),
        nightly_time: s.nightly_time,
        slots,
        sales,
        refresh,
        last_import,
        gmail: gmail_status(&state),
        mail,
        edition: license::status().edition,
    })
}

fn latest_mail(conn: &Connection) -> Result<Vec<MailNote>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT book_id, subject, kind, received_at FROM mail m
             WHERE book_id IS NOT NULL AND received_at = (SELECT MAX(received_at) FROM mail WHERE book_id = m.book_id)",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok(MailNote { book_id: r.get(0)?, subject: r.get(1)?, kind: r.get(2)?, received_at: r.get(3)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    rows
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Detail {
    book: db::Book,
    events: Vec<db::Event>,
    stages: Vec<StageInfo>,
    folder: String,
    jobs: Vec<db::Job>,
    /// research.json, if the Research job has written it.
    research: Option<serde_json::Value>,
    /// Which result files exist: research.md, listing.md, checklist.md.
    files: Vec<String>,
    /// The read-the-reviews-yourself checklist, once research exists.
    review_check: Option<reviews::ReviewCheck>,
    /// quality.json from the last PDF build (the quality check), if any.
    quality: Option<serde_json::Value>,
    /// Preview images in previews\ (cover.png, spread-1.png, …).
    previews: Vec<String>,
    /// Units and royalties per month from imported sales reports.
    sales_months: Vec<sales::Month>,
    /// KDP emails about this book, newest first.
    mails: Vec<MailNote>,
}

const BOOK_FILES: &[&str] = &[
    "research.md",
    "review-notes.md",
    "outline.md",
    "specs.json",
    "interior.pdf",
    "cover.pdf",
    "listing.md",
    "checklist.md",
    "idea.md",
];

#[tauri::command]
fn get_book_detail(state: State<AppState>, id: i64) -> Result<Detail, String> {
    let conn = state.db.lock().unwrap();
    let book = db::get_book(&conn, id)?;
    let events = db::events(&conn, id)?;
    let jobs = db::jobs_for_book(&conn, id)?;
    let sales_months = sales::monthly(&conn, id)?;
    let mails = {
        let mut stmt = conn
            .prepare("SELECT book_id, subject, kind, received_at FROM mail WHERE book_id = ?1 ORDER BY received_at DESC LIMIT 20")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([id], |r| Ok(MailNote { book_id: r.get(0)?, subject: r.get(1)?, kind: r.get(2)?, received_at: r.get(3)? }))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    drop(conn);
    let folder = state.books_dir().join(&book.slug);
    let research = std::fs::read_to_string(folder.join("research.json"))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok());
    let files = BOOK_FILES.iter().filter(|f| folder.join(f).is_file()).map(|f| f.to_string()).collect();
    let review_check = research.as_ref().map(|r| reviews::check(&folder, &book.title, r));
    let quality = std::fs::read_to_string(folder.join("quality.json"))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok());
    let previews = list_previews(&folder);
    Ok(Detail { book, events, stages: stages(), folder: folder.display().to_string(), jobs, research, files, review_check, quality, previews, sales_months, mails })
}

/// PNGs in the book's previews folder, cover first.
fn list_previews(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder.join("previews"))
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".png")).collect())
        .unwrap_or_default();
    names.sort_by_key(|n| (n != "cover.png", n.clone()));
    names
}

fn preview_path(state: &AppState, id: i64, name: &str) -> Result<PathBuf, String> {
    let slug = db::get_book(&state.db.lock().unwrap(), id)?.slug;
    let folder = state.books_dir().join(slug);
    if !list_previews(&folder).iter().any(|n| n == name) {
        return Err(format!("No preview called {name}"));
    }
    Ok(folder.join("previews").join(name))
}

/// A preview image as a data: URL, for the book panel.
#[tauri::command]
fn preview_image(state: State<AppState>, id: i64, name: String) -> Result<String, String> {
    let bytes = std::fs::read(preview_path(&state, id, &name)?).map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", base64(&bytes)))
}

/// Opens a preview full size in the default image viewer.
#[tauri::command]
fn open_preview(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    platform::open_file(&preview_path(&state, id, &name)?)
}

/// Accepts a word in the spelling check from now on (dictionary.txt).
#[tauri::command]
fn add_dictionary_word(state: State<AppState>, word: String) -> Result<(), String> {
    spell::add_to_dictionary(&state.data_dir, &word)?;
    log_line(&state, &format!("Added to dictionary: {word}"));
    Ok(())
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The book, its folder and its research.json (needed for the review links).
fn research_of(state: &AppState, id: i64) -> Result<(db::Book, PathBuf, serde_json::Value), String> {
    let book = db::get_book(&state.db.lock().unwrap(), id)?;
    let folder = state.books_dir().join(&book.slug);
    let research = std::fs::read_to_string(folder.join("research.json"))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .ok_or("This book has no research yet.")?;
    Ok((book, folder, research))
}

/// Opens one checklist link in the default browser. Only links ShelfHelper
/// built from research.json can be opened, never an arbitrary address.
#[tauri::command]
fn open_review_link(state: State<AppState>, id: i64, key: String) -> Result<(), String> {
    let (book, _, research) = research_of(&state, id)?;
    let link = reviews::links(&book.title, &research)
        .into_iter()
        .find(|l| l.key == key)
        .ok_or("That link is no longer in the checklist.")?;
    platform::open_url(&link.url)
}

#[tauri::command]
fn set_review_tick(state: State<AppState>, id: i64, key: String, done: bool) -> Result<(), String> {
    let (book, folder, research) = research_of(&state, id)?;
    reviews::set_tick(&folder, &key, done)?;
    let check = reviews::check(&folder, &book.title, &research);
    if done && !check.links.is_empty() && check.done.len() == check.links.len() {
        db::log_event(&state.db.lock().unwrap(), id, "reviews", "Amazon review checklist done")?;
    }
    Ok(())
}

#[tauri::command]
fn save_review_notes(app: AppHandle, state: State<AppState>, id: i64, notes: String) -> Result<(), String> {
    let (_, folder, _) = research_of(&state, id)?;
    let had = !reviews::read_notes(&folder).is_empty();
    reviews::save_notes(&folder, &notes)?;
    if !had && !notes.trim().is_empty() {
        db::log_event(&state.db.lock().unwrap(), id, "reviews", "Review notes saved (the Listing job reads them)")?;
    }
    changed(&app);
    Ok(())
}

/// Queues Research for a new idea when that setting is on.
fn auto_research(state: &AppState, conn: &Connection, book: &db::Book) {
    if state.settings.lock().unwrap().auto_research {
        if let Err(e) = db::queue_job(conn, book.id, "research", "new idea") {
            log_line(state, &format!("Could not queue research for {}: {e}", book.slug));
        }
    }
}

#[tauri::command]
fn add_idea(app: AppHandle, state: State<AppState>, title: String, notes: Option<String>) -> Result<db::Book, String> {
    let conn = state.db.lock().unwrap();
    let book = db::add_book(&conn, &title, notes.as_deref().unwrap_or(""), "typed", &state.books_dir())?;
    auto_research(&state, &conn, &book);
    drop(conn);
    log_line(&state, &format!("Idea added: {} ({})", book.title, book.slug));
    changed(&app);
    Ok(book)
}

/// Moving a card to Researching or Building queues that stage's job, unless
/// it's already waiting, running or done.
fn queue_for_stage(conn: &Connection, id: i64, stage: &str) -> Result<(), String> {
    let kind = match stage {
        "researching" => "research",
        "building" if license::is_full() => "specs",
        "building" => "listing",
        _ => return Ok(()),
    };
    if !db::has_job(conn, id, kind, &["queued", "running", "done"])? {
        db::queue_job(conn, id, kind, "moved to stage")?;
    }
    Ok(())
}

#[tauri::command]
fn set_stage(app: AppHandle, state: State<AppState>, id: i64, stage: String) -> Result<db::Book, String> {
    let conn = state.db.lock().unwrap();
    let book = db::set_stage(&conn, id, &stage)?;
    queue_for_stage(&conn, id, &stage)?;
    if stage == "in_review" {
        // Moving a book to "In review" means it was uploaded: count it for the week.
        slots::record_upload(&conn, id)?;
    }
    drop(conn);
    log_line(&state, &format!("Stage: {} → {}", book.slug, book.stage));
    changed(&app);
    Ok(book)
}

/// After research: "go" (or "tweak") moves the book to Building and queues its
/// listing; "skip" parks it.
#[tauri::command]
fn research_decision(app: AppHandle, state: State<AppState>, id: i64, go: bool) -> Result<(), String> {
    let result = (|| {
        let conn = state.db.lock().unwrap();
        if go {
            db::set_stage(&conn, id, "building")?;
            queue_for_stage(&conn, id, "building")
        } else {
            db::set_stage(&conn, id, "parked").map(|_| ())
        }
    })();
    let what = if go { "Go" } else { "Skip" };
    match &result {
        Ok(()) => log_line(&state, &format!("Research decision for book {id}: {what}")),
        Err(e) => log_line(&state, &format!("Research decision for book {id} ({what}) failed: {e}")),
    }
    changed(&app);
    result
}

// ---------- jobs ----------

#[tauri::command]
fn queue_job(app: AppHandle, state: State<AppState>, id: i64, kind: String) -> Result<db::Job, String> {
    let job = db::queue_job(&state.db.lock().unwrap(), id, &kind, "by hand")?;
    changed(&app);
    Ok(job)
}

/// Starts the runner for one job now. A finished, failed or cancelled job is
/// queued again first. If another job is running, this one waits its turn.
#[tauri::command]
fn run_job_now(app: AppHandle, state: State<AppState>, job_id: i64) -> Result<String, String> {
    log_line(&state, &format!("Run now clicked: job {job_id}"));
    let conn = state.db.lock().unwrap();
    let job = db::get_job(&conn, job_id)?;
    let job = match job.status.as_str() {
        "queued" => job,
        "running" => return Err("That job is already running.".into()),
        _ => db::queue_job(&conn, job.book_id, &job.kind, "run now")?,
    };
    let busy = !db::running_jobs(&conn)?.is_empty();
    drop(conn);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    platform::hidden_command(&exe)
        .args(["--run-queue", "--job", &job.id.to_string()])
        .spawn()
        .map_err(|e| format!("Could not start the job runner: {e}"))?;
    log_line(&state, &format!("Run now: job {} ({})", job.id, job.kind));
    changed(&app);
    Ok(if busy {
        "Another job is running; this one starts as soon as it finishes.".into()
    } else {
        match job.kind.as_str() {
            "build" => "Building the PDFs. Usually under a minute.".into(),
            "specs" => "Started. Outline & specs usually takes 3–10 minutes; the PDFs build straight after.".into(),
            _ => "Started. This usually takes 3–15 minutes.".into(),
        }
    })
}

#[tauri::command]
fn cancel_job(app: AppHandle, state: State<AppState>, job_id: i64) -> Result<(), String> {
    let pid = db::cancel_job(&state.db.lock().unwrap(), job_id)?;
    if let Some(pid) = pid {
        platform::kill_tree(pid as u32);
    }
    changed(&app);
    Ok(())
}

#[tauri::command]
fn open_job_log(state: State<AppState>, job_id: i64) -> Result<(), String> {
    let job = db::get_job(&state.db.lock().unwrap(), job_id)?;
    if job.log_file.is_empty() {
        return Err("This job hasn't started yet, so it has no log.".into());
    }
    platform::open_file(std::path::Path::new(&job.log_file))
}

fn book_file(state: &AppState, id: i64, name: &str) -> Result<PathBuf, String> {
    if !BOOK_FILES.contains(&name) {
        return Err(format!("Unknown file: {name}"));
    }
    let slug = db::get_book(&state.db.lock().unwrap(), id)?.slug;
    Ok(state.books_dir().join(slug).join(name))
}

#[tauri::command]
fn open_book_file(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    platform::open_file(&book_file(&state, id, &name)?)
}

/// The text of listing.md, for "Copy listing to clipboard".
#[tauri::command]
fn read_listing(state: State<AppState>, id: i64) -> Result<String, String> {
    std::fs::read_to_string(book_file(&state, id, "listing.md")?).map_err(|_| "No listing yet: run the Listing job first.".into())
}

/// The Fill KDP card: every KDP form field with the value to paste.
#[tauri::command]
fn kdp_fill(state: State<AppState>, id: i64) -> Result<kdpfill::FillKdp, String> {
    let slug = db::get_book(&state.db.lock().unwrap(), id)?.slug;
    let author = state.settings.lock().unwrap().author_name.clone();
    Ok(kdpfill::build(&state.books_dir().join(slug), &author, &prompts::load_rules(&state.data_dir)))
}

// ---------- nightly run ----------

fn exe_path() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

/// Reads the Task Scheduler task's state again (takes about a second).
#[tauri::command]
async fn refresh_nightly(app: AppHandle) -> nightly::NightlyStatus {
    let st = tauri::async_runtime::spawn_blocking(move || nightly::status(&exe_path())).await.unwrap_or_default();
    *app.state::<AppState>().nightly.lock().unwrap() = st.clone();
    let _ = app.emit("books-changed", ());
    st
}

/// Sets up (or removes) the nightly Task Scheduler task. Only ever called
/// from the person's click in the app.
#[tauri::command]
async fn set_nightly(app: AppHandle, enabled: bool) -> Result<nightly::NightlyStatus, String> {
    if enabled {
        license::require_full()?;
    }
    let time = app.state::<AppState>().settings.lock().unwrap().nightly_time.clone();
    let hhmm = settings::parse_hhmm(&time).unwrap_or((3, 0));
    let result = tauri::async_runtime::spawn_blocking(move || {
        if enabled {
            nightly::install(&exe_path(), hhmm)
        } else {
            nightly::remove()
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    result?;
    log_line(&app.state::<AppState>(), if enabled { "Nightly run set up" } else { "Nightly run removed" });
    Ok(refresh_nightly(app).await)
}

#[tauri::command]
fn update_book(app: AppHandle, state: State<AppState>, id: i64, title: String, notes: String) -> Result<db::Book, String> {
    let book = db::update_text(&state.db.lock().unwrap(), id, &title, &notes)?;
    changed(&app);
    Ok(book)
}

/// Removes a book from ShelfHelper. Its build folder stays on disk.
#[tauri::command]
fn delete_book(app: AppHandle, state: State<AppState>, id: i64) -> Result<String, String> {
    let book = db::delete_book(&state.db.lock().unwrap(), id)?;
    log_line(&state, &format!("Deleted from list: {} (folder kept)", book.slug));
    let mut current = state.detail_id.lock().unwrap();
    if *current == Some(id) {
        *current = None;
        if let Some(w) = app.get_webview_window("detail") {
            let _ = w.close();
        }
    }
    changed(&app);
    Ok(state.books_dir().join(&book.slug).display().to_string())
}

#[tauri::command]
fn open_book_folder(state: State<AppState>, id: i64) -> Result<(), String> {
    let slug = db::get_book(&state.db.lock().unwrap(), id)?.slug;
    let folder = state.books_dir().join(slug);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    platform::open_folder(&folder)
}

/// Opens the data folder, or its Inbox when `inbox` is true.
#[tauri::command]
fn open_data_folder(state: State<AppState>, inbox: bool) -> Result<(), String> {
    let dir = if inbox { state.inbox_dir() } else { state.data_dir.clone() };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    platform::open_folder(&dir)
}

// ---------- detail window ----------

const DETAIL_WIDTH: f64 = 780.0;

/// Shows a book in the detail window beside the bar (creating the window if needed).
/// Async because creating a window from a synchronous command can hang on Windows.
#[tauri::command]
async fn open_detail(app: AppHandle, id: i64) -> Result<(), String> {
    *app.state::<AppState>().detail_id.lock().unwrap() = Some(id);
    if let Some(w) = app.get_webview_window("detail") {
        let _ = app.emit_to("detail", "show-book", id);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    let (x, y, h) = detail_geometry(&app).unwrap_or((100.0, 80.0, 820.0));
    WebviewWindowBuilder::new(&app, "detail", WebviewUrl::App("detail.html".into()))
        .title("ShelfHelper · book")
        .decorations(false)
        .inner_size(DETAIL_WIDTH, h)
        .min_inner_size(520.0, 400.0)
        .position(x, y)
        .build()
        .map_err(|e| format!("Could not open the book panel: {e}"))?;
    Ok(())
}

/// Left of the bar if there's room on that screen, otherwise to its right.
fn detail_geometry(app: &AppHandle) -> Option<(f64, f64, f64)> {
    let main = app.get_webview_window("main")?;
    let scale = main.scale_factor().ok()?;
    let pos = main.outer_position().ok()?.to_logical::<f64>(scale);
    let size = main.outer_size().ok()?.to_logical::<f64>(scale);
    let monitor_left = main
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.position().to_logical::<f64>(scale).x)
        .unwrap_or(0.0);
    let x = if pos.x - DETAIL_WIDTH >= monitor_left { pos.x - DETAIL_WIDTH } else { pos.x + size.width };
    Some((x, pos.y.max(0.0), size.height.max(400.0)))
}

#[tauri::command]
fn detail_book_id(state: State<AppState>) -> Option<i64> {
    *state.detail_id.lock().unwrap()
}

// ---------- docking and the folded strip ----------

/// Until this time (ms) resize events are ignored: docking itself resizes
/// the window a few times while it settles.
static DOCK_SETTLING_UNTIL: AtomicI64 = AtomicI64::new(0);

fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

#[cfg(target_os = "windows")]
fn hwnd_of(w: &WebviewWindow) -> Option<isize> {
    w.hwnd().ok().map(|h| h.0 as isize)
}
#[cfg(not(target_os = "windows"))]
fn hwnd_of(_w: &WebviewWindow) -> Option<isize> {
    None
}

/// Keeps the bar off the taskbar; the tray icon stands in for its button.
fn off_taskbar(w: &WebviewWindow) {
    let _ = w.set_skip_taskbar(true);
    if let Some(h) = hwnd_of(w) {
        platform::hide_from_taskbar(h);
    }
}

fn is_docked(app: &AppHandle) -> bool {
    app.state::<AppState>().settings.lock().unwrap().docked
}

/// Docks the bar to the right screen edge at its current width (full or strip).
fn dock_window(app: &AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("No window")?;
    let hwnd = hwnd_of(&w).ok_or("Docking isn't available on this system yet.")?;
    let state = app.state::<AppState>();
    // Read the width, then release the lock before moving the window: moving
    // it sends a resize event whose handler needs the lock too.
    let width = state.settings.lock().unwrap().bar_width() as i32;
    DOCK_SETTLING_UNTIL.store(now_ms() + 2000, Ordering::Relaxed);
    let _ = w.unmaximize();
    let _ = w.set_decorations(false);
    off_taskbar(&w);
    platform::dock_right(hwnd, width)?;
    // Removing the title bar finishes a moment later and nudges the window,
    // so put it back in its strip again shortly afterwards.
    let handle = app.clone();
    std::thread::spawn(move || {
        for delay_ms in [150u64, 800] {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            let h = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                platform::hide_from_taskbar(hwnd);
                if is_docked(&h) {
                    let width = h.state::<AppState>().settings.lock().unwrap().bar_width() as i32;
                    let _ = platform::dock_right(hwnd, width);
                }
            });
        }
    });
    let mut s = state.settings.lock().unwrap();
    s.docked = true;
    s.save(&state.settings_path)
}

/// Gives the screen strip back. `remember` = false keeps "docked" on (used
/// when hiding to the tray, so showing the window docks it again).
fn undock_window(app: &AppHandle, remember: bool) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("No window")?;
    if let Some(hwnd) = hwnd_of(&w) {
        platform::undock(hwnd);
    }
    if remember {
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        if s.docked {
            s.docked = false;
            s.save(&state.settings_path)?;
            let width = s.bar_width() as f64;
            drop(s);
            let _ = w.set_decorations(true);
            off_taskbar(&w);
            let w2 = w.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200));
                let _ = w2.set_size(LogicalSize::new(width, 820.0));
                off_taskbar(&w2);
            });
        }
    }
    Ok(())
}

/// Brings the bar onto the main (primary) screen: gives up its strip on the
/// other screen, moves there, and docks again if it was docked.
fn move_to_main_screen(app: &AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("No window")?;
    let monitor = app.primary_monitor().map_err(|e| e.to_string())?.ok_or("No main screen found")?;
    let was_docked = is_docked(app);
    if let Some(hwnd) = hwnd_of(&w) {
        platform::undock(hwnd);
    }
    let _ = w.unmaximize();
    let pos = monitor.position();
    let size = monitor.size();
    let _ = w.set_position(tauri::PhysicalPosition::new(pos.x + (size.width as i32) / 3, pos.y + 60));
    show_main(app);
    if was_docked {
        dock_window(app)?;
    }
    let _ = app.emit("layout-changed", ());
    Ok(())
}

/// Async so Windows can move the window while the command runs.
#[tauri::command]
async fn move_to_main(app: AppHandle) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let h = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(move_to_main_screen(&h));
    })
    .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

#[tauri::command]
fn set_docked(app: AppHandle, docked: bool) -> Result<bool, String> {
    if docked {
        dock_window(&app)?;
    } else {
        undock_window(&app, true)?;
    }
    let _ = app.emit("layout-changed", ());
    Ok(docked)
}

/// Folds the bar to a thin strip, or opens it back up.
#[tauri::command]
fn set_collapsed(app: AppHandle, collapsed: bool) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let (docked, width) = {
        let mut s = state.settings.lock().unwrap();
        s.collapsed = collapsed;
        s.save(&state.settings_path)?;
        (s.docked, s.bar_width())
    };
    if docked {
        dock_window(&app)?;
    } else if let Some(w) = app.get_webview_window("main") {
        DOCK_SETTLING_UNTIL.store(now_ms() + 1000, Ordering::Relaxed);
        let h = w.inner_size().ok().and_then(|s| w.scale_factor().ok().map(|f| s.to_logical::<f64>(f).height));
        let _ = w.set_size(LogicalSize::new(width as f64, h.unwrap_or(820.0)));
    }
    let _ = app.emit("layout-changed", ());
    Ok(collapsed)
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    hide_main(&app);
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        off_taskbar(&w);
        if is_docked(app) {
            let _ = dock_window(app);
        }
        let _ = w.set_focus();
    }
}

fn hide_main(app: &AppHandle) {
    if is_docked(app) {
        let _ = undock_window(app, false); // free the screen strip while hidden
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

// ---------- weekly slots, sales import ----------

/// "Mark as uploaded": checks KDP's weekly limit first. Returns a warning
/// (and doesn't move the book) if the limit is used up, unless `force`.
#[tauri::command]
fn mark_uploaded(app: AppHandle, state: State<AppState>, id: i64, force: bool) -> Result<Option<String>, String> {
    let rules = prompts::load_rules(&state.data_dir);
    let conn = state.db.lock().unwrap();
    if !force {
        if let Some(w) = slots::upload_warning(&conn, &rules, id)? {
            return Ok(Some(w));
        }
    }
    let book = db::set_stage(&conn, id, "in_review")?;
    slots::record_upload(&conn, id)?;
    drop(conn);
    log_line(&state, &format!("Marked as uploaded: {}", book.slug));
    changed(&app);
    Ok(None)
}

#[tauri::command]
fn log_kdp_title(app: AppHandle, state: State<AppState>, format: String, action: String) -> Result<(), String> {
    slots::log_manual(&state.db.lock().unwrap(), &format, &action)?;
    changed(&app);
    Ok(())
}

#[tauri::command]
fn undo_kdp_title(app: AppHandle, state: State<AppState>, format: String) -> Result<bool, String> {
    let undone = slots::undo_manual(&state.db.lock().unwrap(), &format)?;
    changed(&app);
    Ok(undone)
}

/// Asks for a KDP report (.xlsx) and imports it. None = the picker was cancelled.
#[tauri::command]
async fn import_sales(app: AppHandle) -> Result<Option<sales::ImportResult>, String> {
    license::require_full()?;
    use tauri_plugin_dialog::DialogExt;
    let picker = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut d = picker.dialog().file().set_title("Import a KDP sales report").add_filter("KDP report (Excel)", &["xlsx"]);
        if let Some(dl) = dirs::download_dir() {
            d = d.set_directory(dl);
        }
        d.blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    let result = {
        let mut conn = state.db.lock().unwrap();
        sales::import(&mut conn, &path, &state.books_dir())?
    };
    log_line(
        &state,
        &format!("Sales import: {} ({} new rows of {}, {} units; added {:?})", result.file_name, result.rows_new, result.rows_seen, result.units_new, result.added),
    );
    changed(&app);
    Ok(Some(result))
}

// ---------- settings page, start with Windows, backups ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsPage {
    settings: Settings,
    /// Windows starts ShelfHelper at sign-in.
    autostart: bool,
    /// …and it starts this copy (not an older build somewhere else).
    autostart_here: bool,
    exe: String,
    data_dir: String,
    backup_dir: String,
    backups: Vec<backup::BackupInfo>,
    gmail_email: Option<String>,
    nightly_installed: bool,
    version: String,
}

fn settings_page(state: &AppState) -> SettingsPage {
    let settings = state.settings.lock().unwrap().clone();
    let exe = exe_path();
    let cmd = platform::autostart_command();
    let dir = backup::folder(&state.data_dir, &settings.backup_folder);
    SettingsPage {
        autostart: cmd.is_some(),
        autostart_here: cmd.as_deref().map(|c| c.trim_matches('"').eq_ignore_ascii_case(&exe)).unwrap_or(false),
        exe,
        data_dir: state.data_dir.display().to_string(),
        backup_dir: dir.display().to_string(),
        backups: backup::list(&dir).into_iter().take(10).collect(),
        gmail_email: gmail::connected_email(),
        nightly_installed: state.nightly.lock().unwrap().installed,
        version: env!("CARGO_PKG_VERSION").into(),
        settings,
    }
}

#[tauri::command]
fn get_settings_page(state: State<AppState>) -> SettingsPage {
    settings_page(&state)
}

/// Saves the Settings page. The window layout (docked, width, folded) isn't
/// on the page, so those keep their current values.
#[tauri::command]
async fn save_settings(app: AppHandle, settings: Settings) -> Result<SettingsPage, String> {
    let email = settings.kdp_email.trim();
    if !email.is_empty() && !(email.contains('@') && email.contains('.') && !email.contains(' ')) {
        return Err(format!("\"{email}\" doesn't look like an email address."));
    }
    if settings::parse_hhmm(&settings.nightly_time).is_none() {
        return Err("Nightly run time must look like 03:00 (24-hour clock).".into());
    }
    if !settings.backup_folder.trim().is_empty() && !std::path::Path::new(settings.backup_folder.trim()).is_absolute() {
        return Err("The backup folder must be a full path, like D:\\Backups\\ShelfHelper.".into());
    }
    let state = app.state::<AppState>();
    let (time_changed, new_time) = {
        let mut cur = state.settings.lock().unwrap();
        let mut next = settings.clamped();
        next.docked = cur.docked;
        next.docked_width = cur.docked_width;
        next.setup_done = cur.setup_done;
        next.collapsed = cur.collapsed;
        let time_changed = next.nightly_time != cur.nightly_time;
        next.save(&state.settings_path)?;
        *cur = next;
        (time_changed, cur.nightly_time.clone())
    };
    log_line(&state, "Settings saved");
    // Move the nightly task to the new time if it's set up.
    if time_changed && state.nightly.lock().unwrap().installed {
        let hhmm = settings::parse_hhmm(&new_time).unwrap_or((3, 0));
        tauri::async_runtime::spawn_blocking(move || nightly::install(&exe_path(), hhmm))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("Settings saved, but the nightly task couldn't be moved to {new_time}: {e}"))?;
        refresh_nightly(app.clone()).await;
    }
    changed(&app);
    Ok(settings_page(&state))
}

#[tauri::command]
fn set_autostart(state: State<AppState>, enabled: bool) -> Result<SettingsPage, String> {
    platform::set_autostart(enabled, &exe_path())?;
    log_line(&state, if enabled { "Start with Windows: on" } else { "Start with Windows: off" });
    Ok(settings_page(&state))
}

fn backup_dir(state: &AppState) -> PathBuf {
    backup::folder(&state.data_dir, &state.settings.lock().unwrap().backup_folder)
}

fn run_backup(state: &AppState, why: &str) -> Result<backup::BackupInfo, String> {
    license::require_full()?;
    let dir = backup_dir(state);
    let keep = state.settings.lock().unwrap().backup_keep as usize;
    let b = backup::make(&state.db.lock().unwrap(), &state.data_dir, &dir)?;
    let removed = backup::prune(&dir, keep);
    log_line(
        state,
        &format!("Backup ({why}): {} ({} KB){}", b.file_name, b.bytes / 1024, if removed.is_empty() { String::new() } else { format!("; removed {}", removed.join(", ")) }),
    );
    Ok(b)
}

#[tauri::command]
async fn backup_now(app: AppHandle) -> Result<SettingsPage, String> {
    let worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || run_backup(&worker.state::<AppState>(), "by hand"))
        .await
        .map_err(|e| e.to_string())??;
    Ok(settings_page(&app.state::<AppState>()))
}

#[tauri::command]
fn open_backup_folder(state: State<AppState>) -> Result<(), String> {
    let dir = backup_dir(&state);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    platform::open_folder(&dir)
}

/// Asks for a folder. None = cancelled.
#[tauri::command]
async fn pick_folder(app: AppHandle, title: String) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_title(title).blocking_pick_folder())
        .await
        .map_err(|e| e.to_string())?;
    Ok(picked.and_then(|f| f.into_path().ok()).map(|p| p.display().to_string()))
}

/// Writes books + sales .csv files into a folder the person picks, then opens it.
#[tauri::command]
async fn export_csv(app: AppHandle) -> Result<Option<Vec<String>>, String> {
    license::require_full()?;
    use tauri_plugin_dialog::DialogExt;
    let picker = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut d = picker.dialog().file().set_title("Export books and sales (.csv) to this folder");
        if let Some(doc) = dirs::document_dir() {
            d = d.set_directory(doc);
        }
        d.blocking_pick_folder()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(dir) = picked.and_then(|f| f.into_path().ok()) else { return Ok(None) };
    let state = app.state::<AppState>();
    let files = backup::export_csv(&state.db.lock().unwrap(), &dir)?;
    log_line(&state, &format!("Exported {} files to {}", files.len(), dir.display()));
    let _ = platform::open_folder(&dir);
    Ok(Some(files.iter().map(|p| p.display().to_string()).collect()))
}

/// Makes the automatic backup when one is due: a minute after start, then
/// checks every 6 hours.
fn start_backup_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        loop {
            let state = app.state::<AppState>();
            let every = state.settings.lock().unwrap().auto_backup_days;
            if license::is_full() && backup::due(&backup_dir(&state), every) {
                if let Err(e) = run_backup(&state, "automatic") {
                    log_line(&state, &format!("Automatic backup failed: {e}"));
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(6 * 60 * 60));
        }
    });
}

/// Async on purpose: on Windows, building a window inside a plain (sync)
/// command blocks the webview and leaves the new window blank.
#[tauri::command]
async fn open_settings(app: AppHandle) -> Result<(), String> {
    open_settings_window(&app)
}

fn open_settings_window(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    let (x, y, h) = detail_geometry(app).unwrap_or((100.0, 80.0, 820.0));
    let width = 620.0;
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("ShelfHelper · settings")
        .decorations(false)
        .inner_size(width, h.min(860.0))
        .min_inner_size(480.0, 400.0)
        .position(x + DETAIL_WIDTH - width, y)
        .build()
        .map_err(|e| format!("Could not open Settings: {e}"))?;
    Ok(())
}

// ---------- PDF builder setup ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PdfPage {
    status: pdfsetup::PdfStatus,
    progress: PdfSetupProgress,
}

#[tauri::command]
fn pdf_status(state: State<AppState>) -> PdfPage {
    let python_path = state.settings.lock().unwrap().python_path.clone();
    PdfPage { status: pdfsetup::status(&state.data_dir, &python_path), progress: state.pdf_setup.lock().unwrap().clone() }
}

/// Starts "Set up PDF builder" in the background; windows follow along
/// through the "pdf-setup" event and pdf_status.
#[tauri::command]
fn pdf_install(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    license::require_full()?;
    {
        let mut p = state.pdf_setup.lock().unwrap();
        if p.running {
            return Err("The PDF builder is already being set up.".into());
        }
        *p = PdfSetupProgress { running: true, step: "Starting…".into(), ..Default::default() };
    }
    if !db::running_jobs(&state.db.lock().unwrap())?.is_empty() {
        state.pdf_setup.lock().unwrap().running = false;
        return Err("A job is running. Set up the PDF builder when it has finished.".into());
    }
    log_line(&state, "PDF builder setup started");
    let _ = app.emit("pdf-setup", ());
    let data_dir = state.data_dir.clone();
    std::thread::spawn(move || {
        let progress_app = app.clone();
        let progress = move |step: String| {
            progress_app.state::<AppState>().pdf_setup.lock().unwrap().step = step;
            let _ = progress_app.emit("pdf-setup", ());
        };
        let result = pdfsetup::install(&data_dir, &progress);
        let state = app.state::<AppState>();
        {
            let mut p = state.pdf_setup.lock().unwrap();
            p.running = false;
            p.step.clear();
            match &result {
                Ok(summary) => p.finished = summary.clone(),
                Err(e) => p.error = e.clone(),
            }
        }
        match &result {
            Ok(summary) => log_line(&state, &format!("PDF builder set up: {summary}")),
            Err(e) => log_line(&state, &format!("PDF builder setup failed: {e}")),
        }
        let _ = app.emit("pdf-setup", ());
        changed(&app);
    });
    Ok(())
}

// ---------- updates (see updates.rs) ----------

async fn check_update(app: &AppHandle) -> updates::UpdateInfo {
    let (info, log) = updates::check(app, db::now()).await;
    if let Some(line) = log {
        log_line(&app.state::<AppState>(), &line);
    }
    let _ = app.emit("update-changed", ());
    info
}

#[tauri::command]
fn update_status() -> updates::UpdateInfo {
    updates::status()
}

#[tauri::command]
async fn update_check(app: AppHandle) -> updates::UpdateInfo {
    check_update(&app).await
}

/// Downloads the update, checks its signature and starts the installer;
/// ShelfHelper closes while it installs and opens again afterwards.
#[tauri::command]
async fn update_install(app: AppHandle) -> Result<(), String> {
    install_pending_update(&app).await
}

async fn install_pending_update(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if !db::running_jobs(&state.db.lock().unwrap())?.is_empty() {
        return Err("A job is running. Install the update when it has finished.".into());
    }
    if let Some(v) = updates::status().available {
        log_line(&state, &format!("Installing update {v}"));
    }
    let _ = app.emit("update-changed", ());
    let result = updates::install(app).await;
    if let Err(e) = &result {
        log_line(&state, e);
        let _ = app.emit("update-changed", ());
    }
    result
}

/// Checks for updates 2 minutes after start, then once a day.
/// For testing an update end to end without clicking: SHELFHELPER_AUTO_UPDATE=1
/// installs a found update straight away (and checks after 15 s).
fn start_update_watcher(app: AppHandle) {
    if !updates::ENABLED {
        return;
    }
    let auto = std::env::var("SHELFHELPER_AUTO_UPDATE").map(|v| v == "1").unwrap_or(false);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(if auto { 15 } else { 120 }));
        loop {
            let info = tauri::async_runtime::block_on(check_update(&app));
            if auto && info.available.is_some() {
                if let Err(e) = tauri::async_runtime::block_on(install_pending_update(&app)) {
                    log_line(&app.state::<AppState>(), &format!("Automatic test update failed: {e}"));
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(24 * 60 * 60));
        }
    });
}

// ---------- license ----------

#[tauri::command]
fn license_status() -> license::LicenseStatus {
    license::status()
}

/// Enters a key (asks Gumroad, so async).
#[tauri::command]
async fn license_activate(app: AppHandle, key: String) -> Result<license::LicenseStatus, String> {
    let result = tauri::async_runtime::spawn_blocking(move || license::activate(&key)).await.map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    match &result {
        Ok(s) => log_line(&state, &format!("License entered: {} ({})", s.key, s.state)),
        Err(e) => log_line(&state, &format!("License not accepted: {e}")),
    }
    let _ = app.emit("layout-changed", ());
    result
}

#[tauri::command]
async fn license_check_now(app: AppHandle) -> Result<license::LicenseStatus, String> {
    let line = tauri::async_runtime::spawn_blocking(|| license::recheck_if_due(true)).await.map_err(|e| e.to_string())?;
    if let Some(l) = line {
        log_line(&app.state::<AppState>(), &l);
    }
    let _ = app.emit("layout-changed", ());
    Ok(license::status())
}

#[tauri::command]
fn license_remove(app: AppHandle, state: State<AppState>) -> license::LicenseStatus {
    license::remove();
    log_line(&state, "License key removed from this PC");
    let _ = app.emit("layout-changed", ());
    license::status()
}

#[tauri::command]
fn open_buy_page() -> Result<(), String> {
    platform::open_url(license::BUY_URL)
}

/// Re-checks the license about monthly (tries a minute after start, then daily).
fn start_license_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        loop {
            if let Some(line) = license::recheck_if_due(false) {
                log_line(&app.state::<AppState>(), &line);
                let _ = app.emit("layout-changed", ());
            }
            std::thread::sleep(std::time::Duration::from_secs(24 * 60 * 60));
        }
    });
}

// ---------- first-run setup ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SetupPage {
    settings: Settings,
    data_dir: String,
    default_data_dir: String,
    version: String,
    tools: setup::ToolsCheck,
}

#[tauri::command]
fn get_setup_page(state: State<AppState>) -> SetupPage {
    let settings = state.settings.lock().unwrap().clone();
    SetupPage {
        tools: setup::check_tools(&state.data_dir, &settings.python_path),
        settings,
        data_dir: state.data_dir.display().to_string(),
        default_data_dir: platform::default_data_dir().display().to_string(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

/// Is Claude Code installed and signed in? Runs a one-line test prompt.
#[tauri::command]
async fn check_claude(app: AppHandle) -> Result<setup::ClaudeCheck, String> {
    let state = app.state::<AppState>();
    let (path, model) = {
        let s = state.settings.lock().unwrap();
        (s.claude_path.clone(), s.claude_model.clone())
    };
    let result = tauri::async_runtime::spawn_blocking(move || setup::check_claude(&path, &model))
        .await
        .map_err(|e| e.to_string())?;
    log_line(&state, &format!("Claude check: {} {}", result.status, result.version));
    Ok(result)
}

/// Checks a data folder the person typed or picked; returns a warning (or nothing).
#[tauri::command]
fn check_data_folder(folder: String) -> Result<Option<String>, String> {
    setup::check_data_folder(&folder).map(|(_, warning)| warning)
}

/// Saves the setup screen. A different data folder is remembered and
/// ShelfHelper restarts to use it. Returns "restarting" or "done".
#[tauri::command]
async fn finish_setup(app: AppHandle, author_name: String, kdp_email: String, data_folder: String) -> Result<String, String> {
    let author = author_name.trim().to_string();
    if author.is_empty() {
        return Err("Type the author or pen name your books will use.".into());
    }
    let email = kdp_email.trim().to_string();
    if !email.is_empty() && !(email.contains('@') && email.contains('.') && !email.contains(' ')) {
        return Err(format!("\"{email}\" doesn't look like an email address."));
    }
    let state = app.state::<AppState>();
    let (folder, _) = setup::check_data_folder(&data_folder)?;
    let mut s = state.settings.lock().unwrap().clone();
    s.author_name = author;
    s.kdp_email = email;
    s.setup_done = true;

    if folder != state.data_dir {
        // Books aren't moved automatically: don't leave someone's books behind.
        let has_books = db::list_books(&state.db.lock().unwrap()).map(|b| !b.is_empty()).unwrap_or(true);
        if has_books && !folder.join("shelfhelper.db").is_file() {
            return Err(format!(
                "ShelfHelper already has books in {}. To use another folder, quit ShelfHelper, copy that whole folder to the new place, then choose the copy here.",
                state.data_dir.display()
            ));
        }
        // Settings go with the data: write them into the new folder (keeping
        // anything already there from an earlier install), then restart.
        let path = folder.join("settings.json");
        let mut there = if path.is_file() { Settings::load(&path) } else { s.clone() };
        there.author_name = s.author_name.clone();
        there.kdp_email = s.kdp_email.clone();
        there.setup_done = true;
        there.save(&path)?;
        platform::set_data_dir(&folder)?;
        log_line(&state, &format!("Setup: data folder moved to {} (restarting)", folder.display()));
        platform::relaunch_soon(&std::env::current_exe().map_err(|e| e.to_string())?)?;
        let h = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            h.exit(0);
        });
        return Ok("restarting".into());
    }

    s.save(&state.settings_path)?;
    *state.settings.lock().unwrap() = s;
    log_line(&state, "Setup finished");
    if let Some(w) = app.get_webview_window("setup") {
        let _ = w.close();
    }
    show_main(&app);
    changed(&app);
    Ok("done".into())
}

/// "Later" on the setup screen: don't show it again (Settings can reopen it).
#[tauri::command]
async fn skip_setup(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut s = state.settings.lock().unwrap();
        s.setup_done = true;
        s.save(&state.settings_path)?;
    }
    if let Some(w) = app.get_webview_window("setup") {
        let _ = w.close();
    }
    show_main(&app);
    Ok(())
}

#[tauri::command]
async fn open_setup(app: AppHandle) -> Result<(), String> {
    open_setup_window(&app)
}

fn open_setup_window(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("setup") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, "setup", WebviewUrl::App("setup.html".into()))
        .title("ShelfHelper · setup")
        .decorations(false)
        .inner_size(640.0, 760.0)
        .min_inner_size(480.0, 420.0)
        .center()
        .build()
        .map_err(|e| format!("Could not open setup: {e}"))?;
    Ok(())
}

/// Lets a window write to app.log (errors in the page, failed button clicks).
#[tauri::command]
fn log_ui(state: State<AppState>, message: String) {
    let one_line: String = message.replace(['\r', '\n'], " ").chars().take(500).collect();
    log_line(&state, &format!("Window: {one_line}"));
}

// ---------- Gmail watcher (read-only) ----------

fn gmail_state_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("gmail-state.json")
}

fn load_gmail_state(data_dir: &std::path::Path) -> GmailStatus {
    std::fs::read_to_string(gmail_state_path(data_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<GmailStatus>(t.trim_start_matches('\u{feff}')).ok())
        .map(|mut g| {
            g.checking = false; // no check can still be running at start-up
            g
        })
        .unwrap_or_default()
}

fn save_gmail_state(state: &AppState) {
    let s = state.gmail.lock().unwrap().clone();
    if let Ok(text) = serde_json::to_string_pretty(&s) {
        let _ = std::fs::write(gmail_state_path(&state.data_dir), text);
    }
}

fn gmail_status(state: &AppState) -> GmailStatus {
    let mut s = state.gmail.lock().unwrap().clone();
    s.email = gmail::connected_email();
    s.watch = state.settings.lock().unwrap().kdp_email.clone();
    s.has_client = gmail::client_path(&state.data_dir).is_file();
    s
}

/// Stages a KDP email may move a book out of, per kind of email.
fn mail_target(kind: &str, stage: &str) -> Option<&'static str> {
    match kind {
        "live" if ["ready", "in_review", "needs_action"].contains(&stage) => Some("live"),
        "action" if ["ready", "in_review", "live"].contains(&stage) => Some("needs_action"),
        _ => None,
    }
}

/// One Gmail check: new KDP emails → history, card notes and stage moves.
fn check_mail(app: &AppHandle) -> Result<String, String> {
    license::require_full()?;
    let state = app.state::<AppState>();
    let rules = prompts::load_rules(&state.data_dir);
    let base = rules["gmail"]["query"].as_str().unwrap_or("from:amazon.com (KDP OR \"Kindle Direct Publishing\")").to_string();
    let last = state.gmail.lock().unwrap().last_check_epoch;
    // Look back a little past the last check (mail can arrive late); the
    // first check reads the last 60 days.
    let query = match last {
        Some(t) => format!("{base} after:{}", t - 2 * 86_400),
        None => format!("{base} newer_than:60d"),
    };
    let seen: std::collections::HashSet<String> = {
        let conn = state.db.lock().unwrap();
        let mut stmt = conn.prepare("SELECT msg_id FROM mail").map_err(|e| e.to_string())?;
        let ids = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?.filter_map(|r| r.ok()).collect();
        ids
    };
    let started = Utc::now().timestamp();
    let mut mails = gmail::fetch(&state.data_dir, &query, |id| seen.contains(id))?;
    mails.sort_by(|a, b| a.received_at.cmp(&b.received_at));
    let mut moved = Vec::new();
    {
        let conn = state.db.lock().unwrap();
        let books: Vec<db::Book> = db::list_books(&conn)?
            .into_iter()
            .filter(|b| ["ready", "in_review", "live", "needs_action"].contains(&b.stage.as_str()))
            .collect();
        for m in &mails {
            let kind = gmail::classify(&rules, &m.subject, &m.text);
            let book = gmail::match_book(&m.subject, &m.text, &books);
            let mut action = String::new();
            if let Some(b) = book {
                db::log_event(&conn, b.id, "mail", &format!("KDP email: {}", m.subject))?;
                let current = db::get_book(&conn, b.id)?.stage;
                if let Some(to) = mail_target(kind, &current) {
                    db::set_stage(&conn, b.id, to)?;
                    action = format!("moved to {}", db::stage_label(to));
                    moved.push(format!("{} → {}", b.title, db::stage_label(to)));
                }
            }
            conn.execute(
                "INSERT OR IGNORE INTO mail(msg_id, received_at, subject, sender, kind, book_id, action) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![m.id, m.received_at, m.subject, m.from, kind, book.map(|b| b.id), action],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    let mut result = match mails.len() {
        0 => "no new KDP emails".to_string(),
        1 => "1 new KDP email".to_string(),
        n => format!("{n} new KDP emails"),
    };
    if !moved.is_empty() {
        result.push_str(&format!(" · {}", moved.join(", ")));
    }
    {
        let mut g = state.gmail.lock().unwrap();
        g.last_check = db::now();
        g.last_check_epoch = Some(started);
        g.last_result = result.clone();
        g.error.clear();
    }
    save_gmail_state(&state);
    log_line(&state, &format!("Gmail: {result}"));
    if !mails.is_empty() {
        changed(app);
    }
    Ok(result)
}

/// Runs a check and records any error for the footer.
fn check_mail_logged(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    state.gmail.lock().unwrap().checking = true;
    let _ = app.emit("books-changed", ());
    let r = check_mail(app);
    {
        let mut g = state.gmail.lock().unwrap();
        g.checking = false;
        if let Err(e) = &r {
            g.error = e.clone();
            g.last_check = db::now();
        }
    }
    if let Err(e) = &r {
        save_gmail_state(&state);
        log_line(&state, &format!("Gmail check failed: {e}"));
    }
    changed(app);
    r
}

/// Checks Gmail 30 s after start, then every 30 minutes, while connected.
fn start_gmail_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        loop {
            if gmail::connected_email().is_some() && license::is_full() {
                let _ = check_mail_logged(&app);
            }
            std::thread::sleep(std::time::Duration::from_secs(30 * 60));
        }
    });
}

#[tauri::command]
async fn gmail_connect(app: AppHandle) -> Result<String, String> {
    license::require_full()?;
    let state = app.state::<AppState>();
    let data_dir = state.data_dir.clone();
    let watch = state.settings.lock().unwrap().kdp_email.clone();
    let email = tauri::async_runtime::spawn_blocking(move || gmail::connect(&data_dir, &watch, |url| platform::open_url_in_chrome(url)))
        .await
        .map_err(|e| e.to_string())??;
    log_line(&state, &format!("Gmail connected: {email} (read-only)"));
    {
        let mut g = state.gmail.lock().unwrap();
        g.error.clear();
    }
    let checker = app.clone();
    std::thread::spawn(move || {
        let _ = check_mail_logged(&checker);
    });
    changed(&app);
    Ok(email)
}

#[tauri::command]
async fn gmail_check_now(app: AppHandle) -> Result<String, String> {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || check_mail_logged(&a)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn gmail_disconnect(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    gmail::disconnect();
    {
        let mut g = state.gmail.lock().unwrap();
        g.error.clear();
        g.last_result = "disconnected".into();
    }
    save_gmail_state(&state);
    log_line(&state, "Gmail disconnected");
    changed(&app);
    Ok(())
}

/// Opens a Google Cloud page for the Gmail guide, the data folder or the
/// guide window itself.
#[tauri::command]
fn open_gmail_setup(app: AppHandle, state: State<AppState>, what: String) -> Result<(), String> {
    let console = |path: &str| platform::open_url(&format!("https://console.cloud.google.com/{path}"));
    match what.as_str() {
        "guide" => open_gmail_guide_window(&app),
        "project" => console("projectcreate"),
        "api" => console("apis/library/gmail.googleapis.com"),
        "branding" => console("auth/branding"),
        "audience" => console("auth/audience"),
        "clients" | "console" => console("auth/clients"),
        "folder" => platform::open_folder(&state.data_dir),
        _ => Err("Unknown".into()),
    }
}

fn open_gmail_guide_window(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("gmail-guide") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, "gmail-guide", WebviewUrl::App("gmail-guide.html".into()))
        .title("ShelfHelper · Gmail setup")
        .decorations(false)
        .inner_size(700.0, 820.0)
        .min_inner_size(480.0, 420.0)
        .center()
        .build()
        .map_err(|e| format!("Could not open the Gmail guide: {e}"))?;
    Ok(())
}

/// Asks for the downloaded client_secret_….json, checks it is a Desktop app
/// client and saves it as <data>\google-client.json. None = cancelled.
#[tauri::command]
async fn gmail_choose_client(app: AppHandle) -> Result<Option<String>, String> {
    license::require_full()?;
    use tauri_plugin_dialog::DialogExt;
    let picker = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut d = picker.dialog().file().set_title("Choose the Google client file (client_secret_….json)").add_filter("Google client file", &["json"]);
        if let Some(dl) = dirs::download_dir() {
            d = d.set_directory(dl);
        }
        d.blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    let id = gmail::install_client(&state.data_dir, &path)?;
    let short: String = id.chars().take(12).collect();
    log_line(&state, &format!("Gmail: client file saved (client {short}…)"));
    Ok(Some(short))
}

// ---------- Inbox folder watcher ----------

/// Checks <home>\ShelfHelper\Inbox every few seconds and adds each dropped
/// .txt as an idea. The file is moved to Inbox\imported\ first, so it can
/// never be added twice.
fn start_inbox_watcher(app: AppHandle) {
    std::thread::spawn(move || loop {
        let state = app.state::<AppState>();
        let secs = state.settings.lock().unwrap().inbox_poll_seconds as u64;
        std::thread::sleep(std::time::Duration::from_secs(secs));
        let inbox = state.inbox_dir();
        let mut added = 0;
        for idea in inbox::scan(&inbox) {
            let name = idea.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if let Err(e) = inbox::move_to(&idea.file, &inbox.join("imported")) {
                log_line(&state, &format!("Inbox: could not move {name} ({e}); will try again"));
                continue;
            }
            let result = {
                let conn = state.db.lock().unwrap();
                let r = db::add_book(&conn, &idea.title, &idea.notes, "Inbox file", &state.books_dir());
                if let Ok(book) = &r {
                    auto_research(&state, &conn, book);
                }
                r
            };
            match result {
                Ok(book) => {
                    log_line(&state, &format!("Inbox: {name} → {}", book.slug));
                    added += 1;
                }
                Err(e) => log_line(&state, &format!("Inbox: {name} not added: {e} (file is in Inbox\\imported)")),
            }
        }
        if added > 0 {
            changed(&app);
        }
    });
}

pub fn run() {
    let app = tauri::Builder::default()
        // Must be first: a second start (e.g. clicked while the sign-in copy
        // runs) just shows the running bar and exits. The headless
        // --run-queue runner never gets here, so it isn't affected.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(updates::plugin())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = platform::data_dir();
            for sub in ["Inbox", "books", "logs"] {
                std::fs::create_dir_all(data_dir.join(sub))?;
            }
            let settings_path = data_dir.join("settings.json");
            let conn = db::open(&data_dir.join("shelfhelper.db"))?;
            let data_dir_for_state = data_dir.clone();
            app.manage(AppState {
                db: Mutex::new(conn),
                settings: Mutex::new(Settings::load(&settings_path)),
                settings_path,
                data_dir,
                detail_id: Mutex::new(None),
                nightly: Mutex::new(nightly::NightlyStatus::default()),
                gmail: Mutex::new(load_gmail_state(&data_dir_for_state)),
                pdf_setup: Mutex::new(PdfSetupProgress::default()),
            });

            let show = MenuItem::with_id(app, "show", "Show ShelfHelper", true, None::<&str>)?;
            let dock = MenuItem::with_id(app, "dock", "Dock to right edge", true, None::<&str>)?;
            let undock = MenuItem::with_id(app, "undock", "Undock", true, None::<&str>)?;
            let to_main = MenuItem::with_id(app, "to-main", "Move to main screen", true, None::<&str>)?;
            let folder = MenuItem::with_id(app, "folder", "Open data folder", true, None::<&str>)?;
            let prefs = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &dock, &undock, &to_main, &folder, &prefs, &quit])?;
            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip("ShelfHelper")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
                    "dock" => {
                        show_main(app);
                        let _ = set_docked(app.clone(), true);
                    }
                    "undock" => {
                        let _ = set_docked(app.clone(), false);
                    }
                    "to-main" => {
                        let _ = move_to_main_screen(app);
                    }
                    "folder" => {
                        let _ = platform::open_folder(&app.state::<AppState>().data_dir);
                    }
                    "settings" => {
                        let _ = open_settings_window(app);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } =
                        event
                    {
                        let app = tray.app_handle();
                        match app.get_webview_window("main") {
                            Some(w) if w.is_visible().unwrap_or(false) => hide_main(app),
                            _ => show_main(app),
                        }
                    }
                })
                .build(app)?;

            if let Some(w) = app.get_webview_window("main") {
                off_taskbar(&w);
            }
            if !app.state::<AppState>().settings.lock().unwrap().setup_done {
                let _ = open_setup_window(app.handle());
            }
            if is_docked(app.handle()) {
                let _ = dock_window(app.handle());
            } else if let Some(w) = app.get_webview_window("main") {
                let width = app.state::<AppState>().settings.lock().unwrap().bar_width() as f64;
                let _ = w.set_size(LogicalSize::new(width, 820.0));
                let _ = w.set_position(LogicalPosition::new(100.0, 60.0));
            }
            start_inbox_watcher(app.handle().clone());
            start_gmail_watcher(app.handle().clone());
            start_backup_watcher(app.handle().clone());
            start_license_watcher(app.handle().clone());
            start_update_watcher(app.handle().clone());
            if let Err(e) = prompts::ensure_files(&app.state::<AppState>().data_dir) {
                log_line(&app.state::<AppState>(), &format!("Could not write prompt files: {e}"));
            }
            if let Err(e) = tools::install(&app.state::<AppState>().data_dir) {
                log_line(&app.state::<AppState>(), &format!("Could not write the PDF builder: {e}"));
            }
            tauri::async_runtime::spawn(refresh_nightly(app.handle().clone()));
            log_line(&app.state::<AppState>(), &format!("ShelfHelper {} started ({})", env!("CARGO_PKG_VERSION"), exe_path()));
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                if let (WindowEvent::Destroyed, "detail") = (event, window.label()) {
                    *window.app_handle().state::<AppState>().detail_id.lock().unwrap() = None;
                }
                return;
            }
            match event {
                // Closing the bar hides it to the tray; "Quit" in the tray menu exits.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_main(window.app_handle());
                }
                // Dragging the docked bar's inner edge changes its width.
                WindowEvent::Resized(_) => {
                    if now_ms() < DOCK_SETTLING_UNTIL.load(Ordering::Relaxed) {
                        return;
                    }
                    let app = window.app_handle();
                    let seen = app
                        .get_webview_window("main")
                        .and_then(|w| hwnd_of(&w))
                        .and_then(platform::visible_width)
                        .unwrap_or(0)
                        .max(0) as u32;
                    let new_width = {
                        let state = app.state::<AppState>();
                        let s = state.settings.lock().unwrap();
                        let changed = s.docked && !s.collapsed && seen > STRIP_WIDTH && seen.abs_diff(s.docked_width) > 2;
                        changed.then_some(seen.clamp(180, 900))
                    };
                    if let Some(width) = new_width {
                        let state = app.state::<AppState>();
                        state.settings.lock().unwrap().docked_width = width;
                        let _ = dock_window(app);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_overview,
            get_book_detail,
            add_idea,
            set_stage,
            update_book,
            delete_book,
            open_book_folder,
            open_data_folder,
            open_detail,
            detail_book_id,
            set_docked,
            set_collapsed,
            hide_window,
            research_decision,
            queue_job,
            run_job_now,
            move_to_main,
            get_setup_page,
            license_status,
            update_status,
            update_check,
            update_install,
            license_activate,
            license_check_now,
            license_remove,
            open_buy_page,
            pdf_status,
            pdf_install,
            check_claude,
            check_data_folder,
            finish_setup,
            skip_setup,
            open_setup,
            log_ui,
            cancel_job,
            open_job_log,
            open_book_file,
            read_listing,
            kdp_fill,
            open_review_link,
            preview_image,
            open_preview,
            add_dictionary_word,
            set_review_tick,
            save_review_notes,
            refresh_nightly,
            set_nightly,
            mark_uploaded,
            log_kdp_title,
            undo_kdp_title,
            import_sales,
            get_settings_page,
            save_settings,
            set_autostart,
            backup_now,
            open_backup_folder,
            pick_folder,
            export_csv,
            open_settings,
            gmail_connect,
            gmail_check_now,
            gmail_disconnect,
            open_gmail_setup,
            gmail_choose_client
        ])
        .build(tauri::generate_context!())
        .expect("error while starting ShelfHelper");

    app.run(|app, event| {
        // Always give the screen strip back when the app exits.
        if let RunEvent::Exit = event {
            let _ = undock_window(app, false);
        }
    });
}

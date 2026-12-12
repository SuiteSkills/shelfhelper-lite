//! The job runner: `shelfhelper.exe --run-queue [--job N]`.
//!
//! Runs without a window. Windows Task Scheduler starts it at night (whole
//! queue, up to `nightlyMaxJobs`), and the app's "Run now" starts it for one
//! job. Only one runner works at a time (runner.lock); a second one waits its
//! turn. Research, specs and listing jobs are one `claude -p` call each in the
//! book's build folder; the build job runs ShelfHelper's own PDF builder
//! (Python) and the quality check. Everything is logged to logs\jobs\.

use crate::{db, platform, prompts, settings::Settings, tools};
use chrono::Local;
use rusqlite::Connection;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Entry point for `--run-queue`. Returns the process exit code.
pub fn run_cli(args: &[String]) -> i32 {
    let only_job = args
        .iter()
        .position(|a| a == "--job")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<i64>().ok());
    let data_dir = platform::data_dir();
    let log = RunnerLog::new(&data_dir);
    match run(&data_dir, only_job, &log) {
        Ok(n) => {
            log.line(&format!("Runner finished: {n} job(s) run"));
            0
        }
        Err(e) => {
            log.line(&format!("Runner stopped: {e}"));
            1
        }
    }
}

/// logs\runner.log: one line per runner event.
struct RunnerLog(PathBuf);

impl RunnerLog {
    fn new(data_dir: &Path) -> Self {
        let dir = data_dir.join("logs");
        let _ = std::fs::create_dir_all(&dir);
        RunnerLog(dir.join("runner.log"))
    }
    fn line(&self, msg: &str) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.0) {
            let _ = writeln!(f, "{}  [{}] {msg}", Local::now().format("%Y-%m-%d %H:%M:%S"), std::process::id());
        }
    }
}

fn run(data_dir: &Path, only_job: Option<i64>, log: &RunnerLog) -> Result<usize, String> {
    for sub in ["books", "logs/jobs"] {
        std::fs::create_dir_all(data_dir.join(sub)).map_err(|e| e.to_string())?;
    }
    let _ = prompts::ensure_files(data_dir);
    let _ = tools::install(data_dir);
    let settings = Settings::load(&data_dir.join("settings.json"));
    log.line(&match only_job {
        Some(id) => format!("Runner started for job {id}"),
        None => "Runner started for the queue".to_string(),
    });

    let _lock = RunnerLock::acquire(data_dir, Duration::from_secs(4 * 3600), log)?;
    let mut conn = db::open(&data_dir.join("shelfhelper.db"))?;
    let reaped = db::reap_stale(&conn, platform::process_alive)?;
    if reaped > 0 {
        log.line(&format!("Marked {reaped} interrupted job(s) as failed"));
    }

    let max = if only_job.is_some() { 1 } else { settings.nightly_max_jobs as usize };
    let mut count = 0;
    // Quick local jobs queued by a finished job (e.g. the PDF build after
    // specs) run straight after it, even in "Run now" mode, and don't count
    // towards the nightly limit.
    let mut follow_ups: Vec<i64> = Vec::new();
    loop {
        let next = match follow_ups.pop() {
            Some(id) => db::claim_job(&mut conn, Some(id), std::process::id())?,
            None if count < max => {
                count += 1;
                db::claim_job(&mut conn, only_job, std::process::id())?
            }
            None => None,
        };
        let Some(job) = next else {
            if follow_ups.is_empty() {
                break;
            }
            continue;
        };
        log.line(&format!("Job {} ({}) for book {} started", job.id, job.kind, job.book_id));
        let outcome = run_job(&conn, &job, &settings, data_dir);
        log.line(&format!("Job {} ended: {}{}", job.id, outcome.status, first_line(&outcome.error)));
        db::finish_job(&conn, job.id, &outcome)?;
        if outcome.status == "done" {
            match advance(&conn, &job, log) {
                Ok(ids) => follow_ups.extend(ids),
                Err(e) => log.line(&format!("Could not queue the next step for book {}: {e}", job.book_id)),
            }
        }
    }
    Ok(count)
}

/// What happens after a job succeeds:
/// - specs → queue the PDF build (and the listing, if it was never written);
/// - build or listing → when both are done, the book moves to Ready to upload.
/// Returns local jobs to run straight away.
fn advance(conn: &Connection, job: &db::Job, log: &RunnerLog) -> Result<Vec<i64>, String> {
    let id = job.book_id;
    let mut now = Vec::new();
    match job.kind.as_str() {
        "specs" => {
            let build = db::queue_job(conn, id, "build", "after specs")?;
            now.push(build.id);
            if !db::has_job(conn, id, "listing", &["queued", "running", "done"])? {
                db::queue_job(conn, id, "listing", "after specs")?;
            }
        }
        "build" | "listing" => {
            let jobs = db::jobs_for_book(conn, id)?;
            let latest_done = |kind: &str| jobs.iter().find(|j| j.kind == kind).map(|j| j.status == "done").unwrap_or(false);
            let book = db::get_book(conn, id)?;
            // Lite has no PDF builder: a written listing is enough.
            let pdfs_done = latest_done("build") || (!crate::license::is_full() && job.kind == "listing");
            if pdfs_done && latest_done("listing") && ["inbox", "researching", "building", "needs_action"].contains(&book.stage.as_str()) {
                db::set_stage(conn, id, "ready")?;
                let note = if latest_done("build") { "Quality check passed and listing written: ready to upload" } else { "Listing written: ready to upload (make the PDFs yourself in Lite)" };
                db::log_event(conn, id, "ready", note)?;
                log.line(&format!("Book {id} is ready to upload"));
            }
        }
        _ => {}
    }
    Ok(now)
}

fn first_line(s: &str) -> String {
    s.lines().next().map(|l| format!(" ({l})")).unwrap_or_default()
}

// ---------- one runner at a time ----------

struct RunnerLock(PathBuf);

impl RunnerLock {
    /// Takes runner.lock, waiting (up to `max_wait`) while another live runner holds it.
    fn acquire(data_dir: &Path, max_wait: Duration, log: &RunnerLog) -> Result<RunnerLock, String> {
        let path = data_dir.join("runner.lock");
        let start = Instant::now();
        let mut said_waiting = false;
        loop {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let _ = write!(f, "{}", std::process::id());
                    return Ok(RunnerLock(path));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let holder = std::fs::read_to_string(&path).ok().and_then(|t| t.trim().parse::<u32>().ok());
                    match holder {
                        Some(pid) if platform::process_alive(pid) => {
                            if start.elapsed() > max_wait {
                                return Err(format!("Another runner (process {pid}) is still busy; gave up waiting."));
                            }
                            if !said_waiting {
                                log.line(&format!("Waiting for the runner that's busy (process {pid})"));
                                said_waiting = true;
                            }
                            std::thread::sleep(Duration::from_secs(5));
                        }
                        // Left behind by a runner that died: clear it.
                        _ => {
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                }
                Err(e) => return Err(format!("Could not create runner.lock: {e}")),
            }
        }
    }
}

impl Drop for RunnerLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------- running one job ----------

pub(crate) fn failed(error: impl Into<String>) -> db::JobOutcome {
    db::JobOutcome { status: "failed", error: error.into(), warnings: String::new(), cost_usd: None, duration_ms: None }
}

const NOT_SIGNED_IN: &str = "Claude Code isn't signed in for background jobs. Open a terminal, run `claude`, \
type /login and sign in with your Claude account, then click Run now again.";

fn run_job(conn: &Connection, job: &db::Job, settings: &Settings, data_dir: &Path) -> db::JobOutcome {
    let book = match db::get_book(conn, job.book_id) {
        Ok(b) => b,
        Err(e) => return failed(e),
    };
    let folder = data_dir.join("books").join(&book.slug);
    if let Err(e) = std::fs::create_dir_all(&folder) {
        return failed(format!("Could not create the build folder: {e}"));
    }
    if (job.kind == "specs" || job.kind == "build") && !crate::license::is_full() {
        return failed(crate::license::LOCKED);
    }
    if job.kind == "research" && book.stage == "inbox" {
        let _ = db::set_stage(conn, book.id, "researching");
    }
    if db::is_local_job(&job.kind) {
        return crate::build_job::run_build(conn, job, settings, data_dir, &book, &folder);
    }

    // The prompt.
    let rules = prompts::load_rules(data_dir);
    let template = match prompts::load_template(data_dir, &job.kind) {
        Ok(t) => t,
        Err(e) => return failed(e),
    };
    let max_title = rules["listing"]["maxTitleSubtitleChars"].as_u64().unwrap_or(200);
    let notes = if book.notes.trim().is_empty() { "(none)".to_string() } else { book.notes.clone() };
    let prompt = prompts::fill(
        &template,
        &[
            ("title", book.title.clone()),
            ("author", if settings.author_name.trim().is_empty() { "(not set: leave the author blank and tell the author to set authorName in settings.json)".to_string() } else { settings.author_name.trim().to_string() }),
            ("notes", notes),
            ("today", Local::now().format("%Y-%m-%d").to_string()),
            ("folder", folder.display().to_string()),
            ("max_title_chars", max_title.to_string()),
            ("rules", serde_json::to_string_pretty(&rules).unwrap_or_default()),
        ],
    );

    // Its log file.
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let jobs_dir = data_dir.join("logs").join("jobs");
    let log_path = jobs_dir.join(format!("{stamp}-{}-{}.log", book.slug, job.kind));
    let result_path = jobs_dir.join(format!("{stamp}-{}-{}.result.json", book.slug, job.kind));
    let mut log = match std::fs::File::create(&log_path) {
        Ok(f) => f,
        Err(e) => return failed(format!("Could not create the job log: {e}")),
    };
    let _ = writeln!(log, "ShelfHelper job {} · {} · {}\nFolder: {}\nStarted: {}\n\n--- prompt ---\n{prompt}\n--- claude output (errors) ---",
        job.id, job.kind, book.title, folder.display(), Local::now().format("%Y-%m-%d %H:%M:%S"));

    let Some(claude) = platform::find_claude(&settings.claude_path) else {
        return failed("Claude Code (claude.exe) wasn't found. Install it, or put its full path in settings.json → claudePath.");
    };

    // The call: prompt on stdin, JSON result on stdout, only file + web tools,
    // file edits allowed inside the build folder (the working folder).
    let mut cmd = platform::hidden_command(&claude);
    cmd.args(["-p", "--output-format", "json", "--permission-mode", "acceptEdits", "--no-session-persistence"])
        .args(["--allowedTools", "Read,Write,Edit,Glob,Grep,WebSearch,WebFetch"]);
    if !settings.claude_model.trim().is_empty() {
        cmd.args(["--model", settings.claude_model.trim()]);
    }
    // Don't pass on variables from whatever started the app (for example a
    // Claude Code session), so the job runs as a plain, standalone claude.
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy();
        if (k.starts_with("CLAUDE") && k != "CLAUDE_CONFIG_DIR") || k == "AI_AGENT" {
            cmd.env_remove(&key);
        }
    }
    let stdout = match std::fs::File::create(&result_path) {
        Ok(f) => f,
        Err(e) => return failed(format!("Could not create the result file: {e}")),
    };
    let stderr = log.try_clone().map(Stdio::from).unwrap_or_else(|_| Stdio::null());
    cmd.current_dir(&folder).stdin(Stdio::piped()).stdout(Stdio::from(stdout)).stderr(stderr);

    let started = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return failed(format!("Could not start Claude Code ({}): {e}", claude.display())),
    };
    let _ = db::set_job_child(conn, job.id, child.id(), &log_path.display().to_string());
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes());
    } // stdin closes here, so claude starts

    // Wait, checking for "Cancel" and the time limit.
    let limit = Duration::from_secs(settings.job_timeout_minutes as u64 * 60);
    let mut stopped: Option<&str> = None;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if db::get_job(conn, job.id).map(|j| j.status == "cancelled").unwrap_or(false) {
            stopped = Some("cancelled");
        } else if started.elapsed() > limit {
            stopped = Some("timeout");
        }
        if stopped.is_some() {
            platform::kill_tree(child.id());
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_secs(2));
    };
    let measured_ms = started.elapsed().as_millis() as i64;

    let result_text = std::fs::read_to_string(&result_path).unwrap_or_default();
    let result: Value = serde_json::from_str(result_text.trim()).unwrap_or(Value::Null);
    let cost = result["total_cost_usd"].as_f64();
    let duration = result["duration_ms"].as_i64().or(Some(measured_ms));
    let reply = result["result"].as_str().unwrap_or("").to_string();
    let _ = writeln!(log, "\n--- claude reply ---\n{reply}\n\n--- finished {} · exit {:?} · {:.1} min · cost {:?} ---",
        Local::now().format("%Y-%m-%d %H:%M:%S"), exit.and_then(|s| s.code()), measured_ms as f64 / 60000.0, cost);

    let with_stats = |mut o: db::JobOutcome| {
        o.cost_usd = cost;
        o.duration_ms = duration;
        o
    };
    match stopped {
        Some("cancelled") => return with_stats(failed("Cancelled.")),
        Some(_) => {
            return with_stats(failed(format!("Stopped after {} minutes (time limit in settings.json → jobTimeoutMinutes).", settings.job_timeout_minutes)))
        }
        None => {}
    }
    if reply.contains("Not logged in") || reply.contains("/login") {
        return with_stats(failed(NOT_SIGNED_IN));
    }
    let is_error = result["is_error"].as_bool().unwrap_or(true);
    if result.is_null() || is_error || !exit.map(|s| s.success()).unwrap_or(false) {
        let why = if !reply.is_empty() { reply } else { "Claude Code ended with an error; see the job log.".into() };
        return with_stats(failed(why));
    }

    // Check what the job wrote.
    let outcome = match job.kind.as_str() {
        "research" => check_research(conn, &book, &folder),
        "listing" => check_listing(&folder, &rules),
        "specs" => crate::build_job::check_specs(conn, &book, &folder),
        _ => Ok(String::new()),
    };
    match outcome {
        Ok(warnings) => with_stats(db::JobOutcome { status: "done", error: String::new(), warnings, cost_usd: None, duration_ms: None }),
        Err(e) => with_stats(failed(e)),
    }
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = std::fs::read_to_string(path).map_err(|_| format!("The job didn't write {name}."))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{name} isn't valid JSON: {e}"))
}

/// research.md + research.json must exist; the score and verdict go on the card.
fn check_research(conn: &Connection, book: &db::Book, folder: &Path) -> Result<String, String> {
    if !folder.join("research.md").is_file() {
        return Err("The job didn't write research.md.".into());
    }
    let r = read_json(&folder.join("research.json"))?;
    let score = r["nicheScore"].as_f64().filter(|s| (0.0..=10.0).contains(s));
    let verdict = r["verdict"].as_str().map(str::to_lowercase).unwrap_or_default();
    let mut warnings = Vec::new();
    if score.is_none() {
        warnings.push("research.json has no nicheScore between 0 and 10.".to_string());
    }
    let verdict = if ["go", "tweak", "skip"].contains(&verdict.as_str()) {
        verdict
    } else {
        warnings.push("research.json has no verdict (go / tweak / skip).".to_string());
        String::new()
    };
    db::set_research_result(conn, book.id, score, &verdict)?;
    let line = r["oneLine"].as_str().unwrap_or("");
    let score_txt = score.map(|s| format!("{s:.1}/10")).unwrap_or_else(|| "no score".into());
    db::log_event(conn, book.id, "research", &format!("Research: {score_txt}, {} — {line}", if verdict.is_empty() { "no verdict" } else { &verdict }))?;
    Ok(warnings.join("\n"))
}

#[allow(dead_code)] // used by build_job.rs, which the Lite build doesn't have
pub(crate) fn append(path: &Path, text: &str) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().append(true).open(path)?;
    f.write_all(text.as_bytes())
}

fn check_listing(folder: &Path, rules: &Value) -> Result<String, String> {
    for f in ["listing.md", "checklist.md"] {
        if !folder.join(f).is_file() {
            return Err(format!("The job didn't write {f}."));
        }
    }
    let listing = read_json(&folder.join("listing.json"))?;
    Ok(listing_warnings(&listing, rules).join("\n"))
}

/// Checks listing.json against kdp_rules.json. Returns readable warnings.
pub fn listing_warnings(l: &Value, rules: &Value) -> Vec<String> {
    let r = &rules["listing"];
    let max_ts = r["maxTitleSubtitleChars"].as_u64().unwrap_or(200) as usize;
    let max_desc = r["maxDescriptionChars"].as_u64().unwrap_or(4000) as usize;
    let boxes = r["keywordBoxes"].as_u64().unwrap_or(7) as usize;
    let max_kw = r["maxKeywordChars"].as_u64().unwrap_or(50) as usize;
    let cats = r["categories"].as_u64().unwrap_or(3) as usize;
    let chars = |v: &Value| v.as_str().map(|s| s.chars().count()).unwrap_or(0);

    let mut w = Vec::new();
    let title = chars(&l["title"]);
    if title == 0 {
        w.push("No title.".to_string());
    }
    let ts = title + chars(&l["subtitle"]);
    if ts > max_ts {
        w.push(format!("Title + subtitle is {ts} characters; KDP allows {max_ts}."));
    }
    let desc = chars(&l["descriptionHtml"]);
    if desc == 0 {
        w.push("No description.".to_string());
    } else if desc > max_desc {
        w.push(format!("Description is {desc} characters (tags count); KDP allows {max_desc}."));
    }
    let kws: Vec<&str> = l["keywords"].as_array().map(|a| a.iter().filter_map(|k| k.as_str()).collect()).unwrap_or_default();
    if kws.len() != boxes {
        w.push(format!("{} keywords; KDP has {boxes} boxes.", kws.len()));
    }
    for k in kws.iter().filter(|k| k.chars().count() > max_kw) {
        w.push(format!("Keyword over {max_kw} characters: \"{k}\""));
    }
    let n_cats = l["categories"].as_array().map(|a| a.len()).unwrap_or(0);
    if n_cats != cats {
        w.push(format!("{n_cats} categories suggested; expected {cats}."));
    }
    if l["priceUsd"].as_f64().is_none() {
        w.push("No price.".to_string());
    }
    if !l["lowContent"].is_boolean() {
        w.push("Low-content answer missing.".to_string());
    }
    let ai = &l["aiDisclosure"];
    if ai["text"].as_str().unwrap_or("").is_empty() || ai["images"].as_str().unwrap_or("").is_empty() {
        w.push("AI-content disclosure answers missing.".to_string());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn listing_checks() {
        let rules: Value = serde_json::from_str(prompts::KDP_RULES).unwrap();
        let good = json!({
            "title": "Daily Gut Health Log", "subtitle": "Bowel movement tracker",
            "descriptionHtml": "<p>Track it.</p>",
            "keywords": ["a","b","c","d","e","f","g"], "categories": ["x","y","z"],
            "priceUsd": 9.99, "lowContent": true,
            "aiDisclosure": {"text": "AI-generated", "images": "None", "translations": "None"}
        });
        assert!(listing_warnings(&good, &rules).is_empty());
        let mut bad = good.clone();
        bad["keywords"] = json!(["a", "x".repeat(60)]);
        bad["descriptionHtml"] = json!("y".repeat(4001));
        let w = listing_warnings(&bad, &rules);
        assert_eq!(w.len(), 3, "{w:?}");
    }
}

#[cfg(test)]
mod lite_tests {
    use super::*;

    /// In Lite, specs/PDF jobs are refused and a written listing makes the book Ready.
    #[test]
    fn lite_flow() {
        std::env::set_var("SHELFHELPER_FORCE_LITE", "1");
        let dir = std::env::temp_dir().join("shelfhelper-lite-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("books")).unwrap();
        let conn = db::open(&dir.join("t.db")).unwrap();
        let book = db::add_book(&conn, "Lite Test Log", "", "typed", &dir.join("books")).unwrap();
        db::set_stage(&conn, book.id, "building").unwrap();

        let specs = db::queue_job(&conn, book.id, "specs", "test").unwrap();
        let out = run_job(&conn, &specs, &Settings::default(), &dir);
        assert_eq!(out.status, "failed");
        assert!(out.error.contains("ShelfHelper full"), "{}", out.error);

        let listing = db::queue_job(&conn, book.id, "listing", "test").unwrap();
        let done = db::JobOutcome { status: "done", error: String::new(), warnings: String::new(), cost_usd: None, duration_ms: None };
        db::finish_job(&conn, listing.id, &done).unwrap();
        advance(&conn, &listing, &RunnerLog::new(&dir)).unwrap();
        assert_eq!(db::get_book(&conn, book.id).unwrap().stage, "ready");
        std::env::remove_var("SHELFHELPER_FORCE_LITE");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

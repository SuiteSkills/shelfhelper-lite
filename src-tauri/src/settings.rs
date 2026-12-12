//! The person's settings, saved as `settings.json` in the data folder
//! (<home>\ShelfHelper\settings.json). Editable by hand or from the
//! Settings page (⋯ menu → Settings). Nothing personal is hard-coded elsewhere.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The window is docked to the right edge of the screen.
    pub docked: bool,
    /// Width of the docked bar in screen pixels.
    pub docked_width: u32,
    /// Folded down to a thin strip.
    pub collapsed: bool,
    /// The Gmail address that receives KDP account emails (read-only watcher, step 4).
    pub kdp_email: String,
    /// Time zone used for the weekly slot meter and "last checked" times.
    pub time_zone: String,
    /// How often the Inbox folder is checked for dropped .txt ideas.
    pub inbox_poll_seconds: u32,
    /// New ideas get a Research job queued automatically.
    pub auto_research: bool,
    /// Full path to claude.exe; empty = find it on PATH or in ~/.local/bin.
    pub claude_path: String,
    /// Model for jobs (e.g. "opus", "sonnet"); empty = Claude Code's default.
    pub claude_model: String,
    /// A job still running after this many minutes is stopped.
    pub job_timeout_minutes: u32,
    /// Time the nightly queue runs (24-hour HH:MM, local time).
    pub nightly_time: String,
    /// The nightly run stops after this many jobs (keeps usage predictable).
    pub nightly_max_jobs: u32,
    /// Full path to python.exe for the PDF builder; empty = find it on PATH.
    pub python_path: String,
    /// Author (or pen) name for covers and listings.
    pub author_name: String,
    /// Where backups go; empty = <data>\backups.
    pub backup_folder: String,
    /// Make a backup automatically every this many days (0 = only by hand).
    pub auto_backup_days: u32,
    /// How many backups to keep (older ones are deleted).
    pub backup_keep: u32,
    /// The first-run setup screen has been finished (or skipped).
    pub setup_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            docked: true,
            docked_width: 200,
            collapsed: false,
            kdp_email: String::new(),
            time_zone: String::new(),
            inbox_poll_seconds: 5,
            auto_research: true,
            claude_path: String::new(),
            claude_model: String::new(),
            job_timeout_minutes: 60,
            nightly_time: "03:00".into(),
            nightly_max_jobs: 6,
            python_path: String::new(),
            author_name: String::new(),
            backup_folder: String::new(),
            auto_backup_days: 7,
            backup_keep: 10,
            setup_done: false,
        }
    }
}

/// Width of the bar when folded to a strip.
pub const STRIP_WIDTH: u32 = 44;

impl Settings {
    pub fn clamped(mut self) -> Self {
        self.docked_width = self.docked_width.clamp(180, 900);
        self.inbox_poll_seconds = self.inbox_poll_seconds.clamp(2, 300);
        self.job_timeout_minutes = self.job_timeout_minutes.clamp(5, 240);
        self.nightly_max_jobs = self.nightly_max_jobs.clamp(1, 50);
        self.auto_backup_days = self.auto_backup_days.min(90);
        self.backup_keep = self.backup_keep.clamp(1, 100);
        self.kdp_email = self.kdp_email.trim().to_string();
        self.author_name = self.author_name.trim().to_string();
        self.nightly_time = self.nightly_time.trim().to_string();
        if parse_hhmm(&self.nightly_time).is_none() {
            self.nightly_time = "03:00".into();
        }
        self
    }

    /// The width the bar should have right now (full or folded strip).
    pub fn bar_width(&self) -> u32 {
        if self.collapsed { STRIP_WIDTH } else { self.docked_width }
    }

    /// Loads settings, filling in anything new since the file was written
    /// (and saving them back so new options show up in the file).
    pub fn load(path: &Path) -> Settings {
        let loaded = std::fs::read_to_string(path)
            .ok()
            // Skip an invisible byte order mark some editors add.
            .and_then(|t| serde_json::from_str::<Settings>(t.trim_start_matches('\u{feff}')).ok());
        let fresh = loaded.is_none();
        let mut s = loaded.unwrap_or_default().clamped();
        let text = std::fs::read_to_string(path).unwrap_or_default();
        // Settings saved before the setup screen existed belong to someone
        // already using ShelfHelper: don't show them the first-run screen.
        if !fresh && !text.contains("\"setupDone\"") {
            s.setup_done = true;
        }
        let missing_keys = !text.contains("\"setupDone\"");
        if (fresh && !path.exists()) || (!fresh && missing_keys) {
            let _ = s.save(path); // write the defaults so every option can be edited
        }
        s
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("Could not save settings: {e}"))
    }
}

/// "03:00" → (3, 0)
pub fn parse_hhmm(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

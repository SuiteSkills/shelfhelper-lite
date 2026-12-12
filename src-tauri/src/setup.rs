//! First-run setup: the checks behind the setup screen (is Claude Code
//! installed and signed in, is the PDF builder ready, is Gmail set up) and
//! where the data folder lives.

use crate::platform;
use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeCheck {
    /// "ok", "missing", "signed_out" or "error".
    pub status: String,
    pub path: String,
    pub version: String,
    /// One or two plain sentences for the person.
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsCheck {
    pub python: Option<String>,
    pub pdf_packages: bool,
    pub google_client: bool,
}

/// Runs a program with a time limit; returns (finished in time, exit ok, stdout + stderr).
fn run_with_limit(mut cmd: std::process::Command, limit: Duration) -> Result<(bool, bool, String), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    // Read both pipes on their own threads so a full pipe can't stall the program.
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let started = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(st);
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let text = format!("{}\n{}", t_out.join().unwrap_or_default(), t_err.join().unwrap_or_default());
    Ok((status.is_some(), status.map(|s| s.success()).unwrap_or(false), text.trim().to_string()))
}

/// A claude command that runs standalone, like the job runner's.
fn claude_command(claude: &Path) -> std::process::Command {
    let mut cmd = platform::hidden_command(claude);
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy();
        if (k.starts_with("CLAUDE") && k != "CLAUDE_CONFIG_DIR") || k == "AI_AGENT" {
            cmd.env_remove(&key);
        }
    }
    cmd.current_dir(std::env::temp_dir());
    cmd
}

const INSTALL_HELP: &str = "To install it, open PowerShell and run this command: irm https://claude.ai/install.ps1 | iex — then click Check again, and ShelfHelper shows you how to sign in.";

/// What to type in PowerShell to start this claude.exe: just "claude" when
/// it's on PATH, else its full path (the installer doesn't always add
/// %USERPROFILE%\.local\bin to PATH, and a new PowerShell won't find it).
fn start_command(claude: &Path) -> String {
    let on_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| claude.parent().map(|c| c.eq(d.as_path())).unwrap_or(false)))
        .unwrap_or(false);
    if on_path {
        "claude".into()
    } else {
        format!("& \"{}\"", claude.display())
    }
}

fn signed_out_help(claude: &Path) -> String {
    format!(
        "Claude Code is installed but not signed in. Open PowerShell, type  {} auth login  and press Enter. Sign in to your Claude account (Pro or Max) in the browser that opens; if the page shows a code, paste it back into PowerShell and press Enter. Then click Check again.",
        start_command(claude)
    )
}

/// Checks Claude Code: found, version, and a one-line test prompt (signed in?).
pub fn check_claude(configured: &str, model: &str) -> ClaudeCheck {
    let Some(claude) = platform::find_claude(configured) else {
        return ClaudeCheck {
            status: "missing".into(),
            message: if configured.trim().is_empty() {
                format!("Claude Code isn't installed (or isn't on PATH). {INSTALL_HELP}")
            } else {
                format!("Nothing at the Claude Code location in Settings ({}). Clear that field to search automatically, or fix the path.", configured.trim())
            },
            ..Default::default()
        };
    };
    let path = claude.display().to_string();
    let mut v = claude_command(&claude);
    v.arg("--version");
    let version = match run_with_limit(v, Duration::from_secs(30)) {
        Ok((true, true, text)) => text.lines().next().unwrap_or("").trim().to_string(),
        Ok((_, _, text)) => {
            return ClaudeCheck {
                status: "error".into(),
                path,
                message: format!("Claude Code was found but didn't start properly: {}", first_line(&text)),
                ..Default::default()
            }
        }
        Err(e) => {
            return ClaudeCheck { status: "error".into(), path, message: format!("Couldn't start Claude Code: {e}"), ..Default::default() }
        }
    };

    let mut p = claude_command(&claude);
    p.args(["-p", "Reply with just the word OK.", "--output-format", "json", "--no-session-persistence"]);
    if !model.trim().is_empty() {
        p.args(["--model", model.trim()]);
    }
    let (status, message) = match run_with_limit(p, Duration::from_secs(120)) {
        Err(e) => ("error", format!("Couldn't run a test prompt: {e}")),
        Ok((false, _, _)) => ("error", "The test prompt took more than 2 minutes. Check your internet connection and try again.".into()),
        Ok((true, ok, text)) => {
            let lower = text.to_lowercase();
            let is_error = lower.contains("\"is_error\":true") || !ok;
            if !is_error {
                ("ok", "Claude Code is installed and signed in. Jobs will run on your own Claude plan and count toward its usage.".into())
            } else if lower.contains("login") || lower.contains("log in") || lower.contains("api key") || lower.contains("authenticat") || lower.contains("oauth") {
                ("signed_out", signed_out_help(&claude))
            } else if lower.contains("usage limit") || lower.contains("rate limit") {
                ("ok", "Claude Code is signed in, but your plan's usage limit is reached right now. Jobs will work again when it resets.".into())
            } else {
                ("error", format!("The test prompt failed: {}", first_line(&text)))
            }
        }
    };
    ClaudeCheck { status: status.into(), path, version, message }
}

fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("(no message)");
    line.chars().take(300).collect()
}

pub fn check_tools(data_dir: &Path, python_path: &str) -> ToolsCheck {
    let pdf = crate::pdfsetup::status(data_dir, python_path);
    ToolsCheck {
        python: pdf.python.clone(),
        pdf_packages: pdf.packages && pdf.browser,
        google_client: data_dir.join("google-client.json").is_file(),
    }
}

/// Checks a folder chosen for ShelfHelper's data: a full path that can be
/// created and written to. Returns a warning for synced folders.
pub fn check_data_folder(folder: &str) -> Result<(PathBuf, Option<String>), String> {
    let path = PathBuf::from(folder.trim());
    if !path.is_absolute() {
        return Err("The data folder must be a full path, like D:\\ShelfHelper.".into());
    }
    std::fs::create_dir_all(&path).map_err(|e| format!("Couldn't create {}: {e}", path.display()))?;
    let probe = path.join(".shelfhelper-write-test");
    std::fs::write(&probe, b"ok").map_err(|e| format!("Can't write to {}: {e}", path.display()))?;
    let _ = std::fs::remove_file(&probe);
    let lower = path.display().to_string().to_lowercase();
    let warning = ["onedrive", "dropbox", "google drive", "icloud"]
        .iter()
        .any(|s| lower.contains(s))
        .then(|| "This folder looks synced to the cloud. Sync tools can damage ShelfHelper's database while it's being written; a plain local folder is safer. Use the Backups setting for copies.".to_string());
    Ok((path, warning))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_help_gives_a_command_that_works() {
        let off_path = Path::new("C:/Users/Reader/NotOnPath-xyz/claude.exe");
        assert!(signed_out_help(off_path).contains("& \"C:/Users/Reader/NotOnPath-xyz/claude.exe\" auth login"));
        let first_on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).next()).unwrap();
        assert!(signed_out_help(&first_on_path.join("claude.exe")).contains("type  claude auth login  and"));
    }

    #[test]
    fn data_folder_rules() {
        assert!(check_data_folder("relative\\folder").is_err());
        let dir = std::env::temp_dir().join("shelfhelper-setup-test").join("OneDrive").join("Data");
        let (p, warn) = check_data_folder(&dir.display().to_string()).unwrap();
        assert!(p.is_dir());
        assert!(warn.is_some());
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("shelfhelper-setup-test"));
    }

    #[test]
    fn first_line_skips_blanks() {
        assert_eq!(first_line("\n\n  hello \nworld"), "hello");
        assert_eq!(first_line(""), "(no message)");
    }
}

#[cfg(test)]
mod live {
    /// Runs the real check against this PC's Claude Code: cargo test --release live_claude -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_claude() {
        println!("{:?}", super::check_claude("", ""));
        println!("{:?}", super::check_claude("C:/nope/claude.exe", ""));
    }
}

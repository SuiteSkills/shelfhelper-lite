//! Everything that differs between Windows, Mac and Linux lives here:
//! where the data folder is, how to open a folder, and docking.
//! Adding a new platform means filling in this file, nothing else.

use std::path::PathBuf;
use std::process::Command;

/// ShelfHelper's data folder: <home>\ShelfHelper (Inbox, books, logs, database).
/// Deliberately not Documents: that folder is often synced by OneDrive, and a
/// sync tool copying the SQLite database mid-write can corrupt it.
/// A different folder can be chosen on the first-run setup screen; that
/// choice is kept in a small pointer file (see `data_dir_pointer`).
pub fn data_dir() -> PathBuf {
    if let Some(p) = data_dir_pointer()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| PathBuf::from(t.trim().trim_start_matches('\u{feff}')))
        .filter(|p| p.is_absolute() && p.is_dir())
    {
        return p;
    }
    default_data_dir()
}

/// The usual data folder: <home>\ShelfHelper.
pub fn default_data_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("ShelfHelper")
}

/// %APPDATA%\ShelfHelper\data-folder.txt: holds the chosen data folder, if
/// it isn't the usual one. The nightly runner reads it too.
pub fn data_dir_pointer() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("ShelfHelper").join("data-folder.txt"))
}

/// Remembers a chosen data folder (or forgets it, for the usual folder).
pub fn set_data_dir(folder: &std::path::Path) -> Result<(), String> {
    let pointer = data_dir_pointer().ok_or("No settings folder for this user")?;
    if folder == default_data_dir() {
        let _ = std::fs::remove_file(&pointer);
        return Ok(());
    }
    if let Some(dir) = pointer.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&pointer, folder.display().to_string()).map_err(|e| format!("Couldn't save the data folder choice: {e}"))
}

/// Opens a folder in the file manager (File Explorer on Windows).
pub fn open_folder(path: &std::path::Path) -> Result<(), String> {
    if !path.is_dir() {
        return Err(format!("The folder doesn't exist: {}", path.display()));
    }
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer.exe").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(path).spawn();
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open").arg(path).spawn();

    result.map(|_| ()).map_err(|e| format!("Could not open the folder: {e}"))
}

/// Opens an https address in Google Chrome's main profile ("Default"), where
/// the person's Google sign-ins live; falls back to the default browser if
/// Chrome isn't installed. Used for Google sign-in.
pub fn open_url_in_chrome(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https links can be opened.".into());
    }
    #[cfg(target_os = "windows")]
    {
        let mut places: Vec<PathBuf> = Vec::new();
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                places.push(PathBuf::from(base).join(r"Google\Chrome\Application\chrome.exe"));
            }
        }
        if let Some(chrome) = places.into_iter().find(|p| p.is_file()) {
            if Command::new(chrome).args(["--profile-directory=Default", url]).spawn().is_ok() {
                return Ok(());
            }
        }
    }
    open_url(url)
}

/// Opens an https address in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https links can be opened.".into());
    }
    #[cfg(target_os = "windows")]
    let result = Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open").arg(url).spawn();

    result.map(|_| ()).map_err(|e| format!("Could not open the browser: {e}"))
}

/// Opens a file with its default program (e.g. a .md file in your editor).
pub fn open_file(path: &std::path::Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("The file doesn't exist yet: {}", path.display()));
    }
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer.exe").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(path).spawn();
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open").arg(path).spawn();

    result.map(|_| ()).map_err(|e| format!("Could not open the file: {e}"))
}

// ---------- processes (the job runner and claude) ----------

/// A command that runs without flashing a console window.
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Starts `exe` again about two seconds from now, so this copy can quit
/// first (only one copy of ShelfHelper runs at a time).
pub fn relaunch_soon(exe: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let line = format!("/c ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display());
        hidden_command("cmd.exe").raw_arg(line).spawn().map_err(|e| format!("Couldn't restart ShelfHelper: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("sh")
            .arg("-c")
            .arg(format!("sleep 2; \"{}\" &", exe.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Couldn't restart ShelfHelper: {e}"))
    }
}

/// Is a process with this id still running?
#[cfg(target_os = "windows")]
pub fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        ok && code == STILL_ACTIVE as u32
    }
}
#[cfg(not(target_os = "windows"))]
pub fn process_alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).status().map(|s| s.success()).unwrap_or(false)
}

/// Stops a process and everything it started.
pub fn kill_tree(pid: u32) {
    #[cfg(target_os = "windows")]
    let _ = hidden_command("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
    #[cfg(not(target_os = "windows"))]
    let _ = Command::new("kill").args(["-TERM", &format!("-{pid}")]).status();
}

/// Finds the Claude Code command-line program: the path in settings, then
/// PATH, then the default install folder (~/.local/bin).
pub fn find_claude(configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        let p = PathBuf::from(configured.trim());
        return p.is_file().then_some(p);
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let mut dirs_to_try: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        dirs_to_try.push(home.join(".local").join("bin"));
    }
    dirs_to_try.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

/// python.exe for the PDF builder: the setting, else ShelfHelper's own Python
/// (from "Set up PDF builder"), else the first real python on PATH (skipping
/// the Microsoft Store placeholder in WindowsApps), else py.exe.
#[allow(dead_code)] // not used by the Lite build, which has no PDF builder
pub fn find_python(configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        let p = PathBuf::from(configured.trim());
        return p.is_file().then_some(p);
    }
    let own = data_dir().join("runtime").join("python").join("python.exe");
    if own.is_file() {
        return Some(own);
    }
    let dirs_to_try: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let names: &[&str] = if cfg!(windows) { &["python.exe", "py.exe"] } else { &["python3", "python"] };
    for name in names {
        for d in &dirs_to_try {
            let p = d.join(name);
            if p.is_file() && !p.to_string_lossy().to_lowercase().contains("windowsapps") {
                return Some(p);
            }
        }
    }
    None
}

// ---------- docking to the right screen edge ----------

#[cfg(target_os = "windows")]
mod dock_windows;
#[cfg(target_os = "windows")]
pub use dock_windows::{dock_right, hide_from_taskbar, undock, visible_width};

// Not built yet for Mac and Linux: the dock button reports this.
#[cfg(not(target_os = "windows"))]
pub fn dock_right(_hwnd: isize, _width: i32) -> Result<(), String> {
    Err("Docking isn't available on this system yet.".into())
}
#[cfg(not(target_os = "windows"))]
pub fn undock(_hwnd: isize) {}
#[cfg(not(target_os = "windows"))]
pub fn hide_from_taskbar(_hwnd: isize) {}
#[cfg(not(target_os = "windows"))]
pub fn visible_width(_hwnd: isize) -> Option<i32> {
    None
}

// ---------- start with Windows ----------

/// The per-user "Run" key: programs Windows starts when you sign in.
/// (Windows Settings → Apps → Startup can still switch the entry off.)
#[cfg(target_os = "windows")]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
pub const AUTOSTART_NAME: &str = "ShelfHelper";

/// The command Windows runs at sign-in for ShelfHelper, if there is one.
pub fn autostart_command() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let out = hidden_command("reg.exe").args(["query", RUN_KEY, "/v", AUTOSTART_NAME]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let line = text.lines().find(|l| l.trim_start().starts_with(AUTOSTART_NAME))?;
        let (_, value) = line.split_once("REG_SZ")?;
        Some(value.trim().to_string())
    }
    #[cfg(not(target_os = "windows"))]
    None
}

/// Turns "start ShelfHelper when I sign in to Windows" on (for `exe`) or off.
pub fn set_autostart(enabled: bool, exe: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let out = if enabled {
            let value = format!("\"{exe}\"");
            hidden_command("reg.exe").args(["add", RUN_KEY, "/v", AUTOSTART_NAME, "/t", "REG_SZ", "/d", &value, "/f"]).output()
        } else {
            if autostart_command().is_none() {
                return Ok(());
            }
            hidden_command("reg.exe").args(["delete", RUN_KEY, "/v", AUTOSTART_NAME, "/f"]).output()
        }
        .map_err(|e| format!("Could not run reg.exe: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("Windows refused the change: {}", String::from_utf8_lossy(&out.stderr).trim()))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (enabled, exe);
        Err("Start with Windows is only available on Windows.".into())
    }
}

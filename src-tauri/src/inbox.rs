//! Watches <home>\ShelfHelper\Inbox for dropped .txt ideas.
//! First non-empty line = title, the rest = notes. Each imported file is moved
//! to Inbox\imported\ so it's never read twice (nothing is deleted).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// One idea found in the Inbox folder.
pub struct DroppedIdea {
    pub file: PathBuf,
    pub title: String,
    pub notes: String,
}

pub fn parse(text: &str) -> Option<(String, String)> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut lines = text.lines();
    let title = lines.by_ref().map(str::trim).find(|l| !l.is_empty())?.to_string();
    let notes = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    let title = title.trim_start_matches('#').trim();
    // "TITLE: My Book" → "My Book" (idea files often label their lines).
    let title = match title.split_once(':') {
        Some((label, rest)) if label.trim().eq_ignore_ascii_case("title") => rest.trim(),
        _ => title,
    };
    Some((title.to_string(), notes))
}

/// .txt files in the folder that haven't changed for a second (so a file still
/// being written isn't read half-way). Empty or unreadable files are moved to
/// Inbox\skipped\.
pub fn scan(inbox: &Path) -> Vec<DroppedIdea> {
    let mut found = Vec::new();
    let Ok(rd) = std::fs::read_dir(inbox) else { return found };
    for e in rd.flatten() {
        let path = e.path();
        let is_txt = path.extension().map(|x| x.eq_ignore_ascii_case("txt")).unwrap_or(false);
        if !path.is_file() || !is_txt {
            continue;
        }
        let settled = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| SystemTime::now().duration_since(m).ok())
            .map(|age| age > Duration::from_secs(1))
            .unwrap_or(false);
        if !settled {
            continue;
        }
        let parsed = std::fs::read(&path).ok().map(|b| String::from_utf8_lossy(&b).into_owned()).and_then(|t| parse(&t));
        match parsed {
            Some((title, notes)) if !title.is_empty() => found.push(DroppedIdea { file: path, title, notes }),
            _ => {
                let _ = move_to(&path, &inbox.join("skipped"));
            }
        }
    }
    found
}

/// Moves a file into `dir`, adding a time stamp so names never clash.
pub fn move_to(file: &Path, dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    std::fs::rename(file, dir.join(format!("{stamp}-{name}")))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn strips_a_title_label() {
        let (t, n) = parse("TITLE: 90 in 90: A Meeting Journal
SUBTITLE: x").unwrap();
        assert_eq!(t, "90 in 90: A Meeting Journal");
        assert_eq!(n, "SUBTITLE: x");
        assert_eq!(parse("Ratio: 3 to 1 Workbook").unwrap().0, "Ratio: 3 to 1 Workbook");
    }

    #[test]
    fn parses_title_and_notes() {
        let (t, n) = parse("\u{feff}\r\n# Hiking log\r\nfor retirees\r\n\r\nlarge print\r\n").unwrap();
        assert_eq!(t, "Hiking log");
        assert_eq!(n, "for retirees\n\nlarge print");
        assert!(parse("   \n\n").is_none());
    }
}

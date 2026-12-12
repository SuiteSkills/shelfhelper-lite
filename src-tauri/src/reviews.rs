//! "Read the reviews yourself" checklist. When research couldn't read Amazon
//! (Amazon often blocks automated visits), the book panel lists Amazon links to
//! open in the person's own browser. Ticks are kept in review-check.json and
//! notes in review-notes.md, both in the book's folder; the Listing job reads
//! review-notes.md.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub const STATE_FILE: &str = "review-check.json";
pub const NOTES_FILE: &str = "review-notes.md";
const NOTES_HEADER: &str = "# Review notes (from reading Amazon reviews by hand)\n\n";
const MAX_PRODUCTS: usize = 5;
const MAX_SEARCHES: usize = 3;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub key: String,
    pub label: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct State {
    done: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCheck {
    /// Research says (or it looks like) Amazon couldn't be read.
    pub needed: bool,
    pub links: Vec<Link>,
    pub done: Vec<String>,
    pub notes: String,
}

/// True when research flagged Amazon as blocked, or (older research without the
/// flag) when no competitor has a rating or review count.
pub fn needed(research: &Value) -> bool {
    if let Some(b) = research.get("amazonBlocked").and_then(Value::as_bool) {
        return b;
    }
    let comps = research.get("competitors").and_then(Value::as_array);
    match comps {
        Some(c) if !c.is_empty() => c.iter().all(|x| x.get("rating").map_or(true, Value::is_null) && x.get("reviews").map_or(true, Value::is_null)),
        _ => false,
    }
}

/// The Amazon product code in a /dp/ or /gp/product/ link.
fn asin(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !lower.contains("amazon.") {
        return None;
    }
    for marker in ["/dp/", "/gp/product/", "/product-reviews/"] {
        if let Some(i) = lower.find(marker) {
            let code: String = url[i + marker.len()..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if code.len() == 10 {
                return Some(code.to_ascii_uppercase());
            }
        }
    }
    None
}

fn encode(q: &str) -> String {
    let mut out = String::new();
    for b in q.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn short(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>().trim_end())
    }
}

/// Amazon search pages (books only) for the buyer search terms, then the
/// critical-reviews page of each competitor with an Amazon link.
pub fn links(title: &str, research: &Value) -> Vec<Link> {
    let mut out = Vec::new();
    let mut terms: Vec<String> = research
        .get("searchTerms")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).filter(|t| !t.trim().is_empty()).collect())
        .unwrap_or_default();
    if terms.is_empty() {
        terms.push(title.to_string());
    }
    for t in terms.iter().take(MAX_SEARCHES) {
        out.push(Link {
            key: format!("search:{}", t.trim().to_lowercase()),
            label: format!("Search Amazon books: \u{201c}{}\u{201d}. Note the top 5 and their star ratings", short(t, 60)),
            url: format!("https://www.amazon.com/s?k={}&i=stripbooks", encode(t)),
        });
    }
    let mut seen = Vec::new();
    for c in research.get("competitors").and_then(Value::as_array).into_iter().flatten() {
        let Some(code) = c.get("url").and_then(Value::as_str).and_then(asin) else { continue };
        if seen.contains(&code) {
            continue;
        }
        seen.push(code.clone());
        let name = c.get("title").and_then(Value::as_str).unwrap_or(&code);
        out.push(Link {
            key: format!("asin:{code}"),
            label: format!("1–3★ reviews: {}", short(name, 70)),
            url: format!("https://www.amazon.com/product-reviews/{code}/?filterByStar=critical"),
        });
        if seen.len() == MAX_PRODUCTS {
            break;
        }
    }
    out
}

fn read_state(folder: &Path) -> State {
    std::fs::read_to_string(folder.join(STATE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

/// The notes as typed (without the file's header line).
pub fn read_notes(folder: &Path) -> String {
    let text = std::fs::read_to_string(folder.join(NOTES_FILE)).unwrap_or_default();
    text.trim_start_matches('\u{feff}').strip_prefix(NOTES_HEADER).unwrap_or(&text).trim_end().to_string()
}

pub fn check(folder: &Path, title: &str, research: &Value) -> ReviewCheck {
    let links = links(title, research);
    let keys: Vec<&str> = links.iter().map(|l| l.key.as_str()).collect();
    let done = read_state(folder).done.into_iter().filter(|k| keys.contains(&k.as_str())).collect();
    ReviewCheck { needed: needed(research), links, done, notes: read_notes(folder) }
}

pub fn set_tick(folder: &Path, key: &str, done: bool) -> Result<(), String> {
    let mut st = read_state(folder);
    st.done.retain(|k| k != key);
    if done {
        st.done.push(key.to_string());
    }
    let text = serde_json::to_string_pretty(&st).map_err(|e| e.to_string())?;
    std::fs::write(folder.join(STATE_FILE), text).map_err(|e| format!("Could not save the tick: {e}"))
}

/// Saves the notes; empty notes delete the file so jobs don't read a blank one.
pub fn save_notes(folder: &Path, notes: &str) -> Result<(), String> {
    let p = folder.join(NOTES_FILE);
    if notes.trim().is_empty() {
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("Could not clear the notes: {e}"))?;
        }
        return Ok(());
    }
    std::fs::write(&p, format!("{NOTES_HEADER}{}\n", notes.trim_end())).map_err(|e| format!("Could not save the notes: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builds_links_and_detects_blocking() {
        let r = json!({
            "competitors": [
                {"title": "Poop Log Book", "url": "https://www.amazon.com/Poop-Log-Book/dp/B09RV377ZQ", "rating": null, "reviews": null},
                {"title": "Same again", "url": "https://www.amazon.com/x/dp/B09RV377ZQ?th=1", "rating": null, "reviews": null},
                {"title": "Elsewhere", "url": "https://www.target.com/p/x/-/A-90345994", "rating": null, "reviews": null}
            ]
        });
        assert!(needed(&r));
        let l = links("Gut & Health Log", &r);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].url, "https://www.amazon.com/s?k=Gut+%26+Health+Log&i=stripbooks");
        assert_eq!(l[1].url, "https://www.amazon.com/product-reviews/B09RV377ZQ/?filterByStar=critical");

        let r2 = json!({"amazonBlocked": false, "searchTerms": ["ibs journal", "bowel tracker"], "competitors": []});
        assert!(!needed(&r2));
        assert_eq!(links("x", &r2).len(), 2);
        assert!(!needed(&json!({"competitors": [{"rating": 4.5, "reviews": 12}]})));
    }

    #[test]
    fn ticks_and_notes_round_trip() {
        let dir = std::env::temp_dir().join(format!("sh-reviews-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = json!({"searchTerms": ["a"], "competitors": []});
        set_tick(&dir, "search:a", true).unwrap();
        set_tick(&dir, "search:gone", true).unwrap();
        save_notes(&dir, "Pages too thin\n").unwrap();
        let c = check(&dir, "t", &r);
        assert_eq!(c.done, vec!["search:a".to_string()]);
        assert_eq!(c.notes, "Pages too thin");
        set_tick(&dir, "search:a", false).unwrap();
        save_notes(&dir, "  ").unwrap();
        let c = check(&dir, "t", &r);
        assert!(c.done.is_empty() && c.notes.is_empty() && !dir.join(NOTES_FILE).exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}

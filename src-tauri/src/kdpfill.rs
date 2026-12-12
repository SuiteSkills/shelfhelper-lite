//! The book panel's "Fill KDP" card: every field of KDP's paperback form,
//! in the order KDP shows them, with the value to paste. Built from
//! listing.json and specs.json in the book's folder, the author name in
//! settings and kdp_rules.json. ShelfHelper never touches KDP: the person
//! copies each value and pastes it in themselves.

use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub label: String,
    pub value: String,
    /// Show a Copy button (text to paste) rather than a choice to make.
    pub copy: bool,
    /// A short hint under the value.
    pub note: String,
    /// Something only the person should decide or confirm (rights, AI, publish).
    pub yours: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub title: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FillKdp {
    pub sections: Vec<Section>,
    /// What's missing (e.g. no listing.json yet).
    pub missing: Vec<String>,
}

fn copy(label: &str, value: impl Into<String>, note: &str) -> Field {
    Field { label: label.into(), value: value.into(), copy: true, note: note.into(), yours: false }
}
fn pick(label: &str, value: impl Into<String>, note: &str) -> Field {
    Field { label: label.into(), value: value.into(), copy: false, note: note.into(), yours: false }
}
fn yours(label: &str, value: impl Into<String>, note: &str) -> Field {
    Field { label: label.into(), value: value.into(), copy: false, note: note.into(), yours: true }
}

fn read(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn s(v: &Value) -> String {
    match v {
        Value::String(t) => t.trim().to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// "Jane Q Writer" → ("Jane Q", "Writer"); a single word goes in Last name.
pub fn split_name(name: &str) -> (String, String) {
    let name = name.trim();
    match name.rsplit_once(' ') {
        Some((first, last)) => (first.trim().to_string(), last.trim().to_string()),
        None => (String::new(), name.to_string()),
    }
}

/// The 60% minimum prices from kdp_rules.json, as one readable line.
fn royalty_line(rules: &Value) -> String {
    rules["paperbackForm"]["royalty60MinPrice"]
        .as_object()
        .map(|m| m.iter().filter(|(k, _)| *k != "Amazon.com").map(|(k, v)| format!("{k} {}", s(v))).collect::<Vec<_>>().join(" · "))
        .unwrap_or_default()
}

pub fn build(book_dir: &Path, author: &str, rules: &Value) -> FillKdp {
    let mut missing = Vec::new();
    let listing = read(&book_dir.join("listing.json")).unwrap_or_else(|| {
        missing.push("listing.json (run the Listing copy job)".to_string());
        Value::Null
    });
    let specs = read(&book_dir.join("specs.json")).unwrap_or_else(|| {
        missing.push("specs.json (run the Outline & specs job)".to_string());
        Value::Null
    });
    for f in ["interior.pdf", "cover.pdf"] {
        if !book_dir.join(f).is_file() {
            missing.push(format!("{f} (build the PDFs)"));
        }
    }
    let low = listing["lowContent"].as_bool().or_else(|| specs["lowContent"].as_bool()).unwrap_or(false);
    let author = if author.trim().is_empty() { s(&specs["cover"]["author"]) } else { author.trim().to_string() };
    let (first, last) = split_name(&author);

    // ---- page 1: Paperback Details
    let mut details = vec![
        pick("Language", "English", ""),
        copy("Book title", s(&listing["title"]), ""),
        copy("Subtitle", s(&listing["subtitle"]), ""),
        copy("Author · First name", first, "Prefix, middle name and suffix stay empty"),
        copy("Author · Last name", last, ""),
        copy("Description (HTML)", s(&listing["descriptionHtml"]), "In KDP's description box click Source, paste, then click Source again to check the bold text and bullets"),
        yours("Publishing rights", "I own the copyright and I hold necessary publishing rights", "Your statement: tick it yourself"),
        pick("Sexually explicit images or title", "No", "Reading age: leave blank"),
        pick("Primary marketplace", "Amazon.com", ""),
    ];
    let note = s(&rules["paperbackForm"]["categories"]);
    for (i, c) in listing["categories"].as_array().cloned().unwrap_or_default().iter().enumerate() {
        let path = s(c).replace(" > ", " › ");
        details.push(pick(&format!("Category {}", i + 1), path, if i == 0 { &note } else { "" }));
    }
    details.push(pick("Low-content book", if low { "Tick it" } else { "Leave unticked" }, ""));
    details.push(pick("Large-print book", "Leave unticked", ""));
    for (i, k) in listing["keywords"].as_array().cloned().unwrap_or_default().iter().enumerate() {
        details.push(copy(&format!("Keyword {}", i + 1), s(k), ""));
    }
    details.push(pick("Then", "Save and Continue", ""));

    // ---- page 2: Paperback Content
    let trim = format!("{} x {} in", s(&specs["trim"]["widthIn"]), s(&specs["trim"]["heightIn"]));
    let ink = s(&specs["ink"]);
    let paper = s(&specs["paper"]);
    let ink_paper = match ink.as_str() {
        "black" | "" => format!("Black and white interior with {} paper", if paper.is_empty() { "white" } else { &paper }),
        "premium" | "premium color" => "Premium color interior with white paper".to_string(),
        _ => "Standard color interior with white paper".to_string(),
    };
    let ai = &listing["aiDisclosure"];
    let content = vec![
        pick("ISBN", if low { "Publish without an ISBN" } else { "Get a free KDP ISBN (or add your own)" }, &s(&listing["isbnPlan"])),
        pick("Ink and paper", ink_paper, ""),
        pick("Trim size", trim, ""),
        pick("Bleed", if specs["bleed"].as_bool().unwrap_or(false) { "Bleed (PDF only)" } else { "No Bleed" }, ""),
        pick("Cover finish", "Matte", "Glossy is fine too"),
        pick("Manuscript", "Upload manuscript → interior.pdf", "Open build folder (below) shows the file"),
        pick("Book cover", "Upload a cover you already have → cover.pdf", ""),
        pick("Barcode", "Leave unticked", "KDP adds its barcode in the clear box on the back cover"),
        yours("AI: texts", s(&ai["text"]), "Your answer: KDP asks for the tool (Claude, Anthropic)"),
        yours("AI: images", s(&ai["images"]), ""),
        yours("AI: translations", s(&ai["translations"]), ""),
        yours("Launch Previewer", "Page through it, then Approve", "Red and black dashed lines are KDP's guides, not errors; real problems are listed on the left"),
        pick("Then", "Save and Continue", "Optional first: Request proof for a printed copy"),
    ];

    // ---- page 3: Rights & Pricing
    let price = listing["priceUsd"].as_f64().map(|p| format!("{p:.2}")).unwrap_or_default();
    let pricing = vec![
        pick("Territories", "All territories (worldwide rights)", ""),
        copy("Amazon.com list price (USD)", price, "Check the royalty shows 60%"),
        pick("Other marketplaces", "Raise any below its 60% price", &royalty_line(rules)),
        yours("Publish Your Paperback Book", "Your click", "Then click Mark as uploaded on this book"),
    ];

    FillKdp {
        sections: vec![
            Section { title: "1 · Paperback Details".into(), fields: details },
            Section { title: "2 · Paperback Content".into(), fields: content },
            Section { title: "3 · Rights & Pricing".into(), fields: pricing },
        ],
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_fields_from_listing_and_specs() {
        let dir = std::env::temp_dir().join(format!("sh-fill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("listing.json"),
            r#"{"title":"Gut Log","subtitle":"A Tracker","descriptionHtml":"<p>Hi</p>","keywords":["a","b"],
                "categories":["Books > Health > IBS"],"priceUsd":9.99,"lowContent":true,"isbnPlan":"none",
                "aiDisclosure":{"text":"Yes","images":"No","translations":"No"}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("specs.json"), r#"{"trim":{"widthIn":6,"heightIn":9},"ink":"black","paper":"cream","bleed":false}"#).unwrap();
        let rules = serde_json::json!({"paperbackForm": {"royalty60MinPrice": {"Amazon.com": "9.99 USD", "Amazon.co.uk": "7.99 GBP"}}});
        let f = build(&dir, "Jane Q Writer", &rules);
        assert_eq!(f.missing, vec!["interior.pdf (build the PDFs)".to_string(), "cover.pdf (build the PDFs)".to_string()]);
        let all: Vec<&Field> = f.sections.iter().flat_map(|s| &s.fields).collect();
        let get = |l: &str| all.iter().find(|f| f.label == l).map(|f| f.value.clone()).unwrap();
        assert_eq!(get("Author · First name"), "Jane Q");
        assert_eq!(get("Author · Last name"), "Writer");
        assert_eq!(get("Keyword 2"), "b");
        assert_eq!(get("Category 1"), "Books › Health › IBS");
        assert_eq!(get("Ink and paper"), "Black and white interior with cream paper");
        assert_eq!(get("Trim size"), "6 x 9 in");
        assert_eq!(get("ISBN"), "Publish without an ISBN");
        assert_eq!(get("Amazon.com list price (USD)"), "9.99");
        assert!(all.iter().find(|f| f.label == "Other marketplaces").unwrap().note.contains("Amazon.co.uk 7.99 GBP"));
        assert!(all.iter().filter(|f| f.yours).any(|f| f.label == "Publishing rights"));
        assert_eq!(split_name("Cher"), (String::new(), "Cher".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod dump {
    /// `SH_FILL_DIR=<book folder> cargo test dump_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump_real() {
        let dir = std::path::PathBuf::from(std::env::var("SH_FILL_DIR").unwrap());
        let rules: serde_json::Value = serde_json::from_str(crate::prompts::KDP_RULES).unwrap();
        println!("FILLJSON{}", serde_json::to_string(&super::build(&dir, "Jane Q Writer", &rules)).unwrap());
    }
}

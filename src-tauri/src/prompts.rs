//! The job prompts and KDP rules. Defaults are written once to
//! <data>\prompts\*.md and <data>\kdp_rules.json; after that the files on disk
//! are used, so they can be edited without rebuilding the app.

use std::path::Path;

pub const RESEARCH: &str = r#"You are the Research step of ShelfHelper, a tool that prepares Amazon KDP paperback books. The author uploads to KDP by hand; you never log into any website and never open KDP's author pages (kdp.amazon.com/bookshelf etc.). Public Amazon product and search pages and KDP's public help pages are fine.

You are working in this book's build folder (the current folder). Today is {{today}}.

BOOK IDEA: {{title}}

AUTHOR'S NOTES:
{{notes}}

GOAL: decide whether this book is worth making, and how to make it clearly better than what already sells. Use WebSearch and WebFetch only; no paid tools.

RESEARCH
1. Demand signals: the words buyers actually search (Amazon search suggestions, Google wording), how many competing paperbacks appear, Best Sellers Rank of top results where visible, buyers asking for this on forums/Reddit.
2. The top ~8 competing paperbacks: title, subtitle, price, page count, trim size, star rating and review count, and URL. Mark anything you could not see as unverified.
3. What reviewers complain about (1–3 star reviews, and complaints inside good reviews). Group into themes; quote briefly (under 15 words each). These complaints are our angle.
4. Target buyer: who buys it, for whom, and when.
5. Recommended specs: title, subtitle (title + subtitle at most {{max_title_chars}} characters together), trim size, page count, paper (white/cream), ink, bleed, price in USD, low-content yes/no and why.
6. Risks: trademarks in the niche, medical/legal claims to avoid, saturation, seasonality.

SCORE (0–10) = demand (0–4) + competition gap (0–3) + how well we can differentiate (0–3). Show the parts.
VERDICT: "go", "tweak" (worth it with the changes you name) or "skip".

WRITE EXACTLY TWO FILES in the current folder:

research.md — a readable report with these sections in order:
  # Verdict: <go/tweak/skip> · <score>/10   (one paragraph why)
  ## Demand
  ## Competitors   (a table)
  ## Reviewer complaints → how we fix them
  ## Buyer & angle
  ## Recommended specs
  ## Risks
  ## Sources   (URLs)

research.json — valid JSON, exactly this shape (use null for anything unknown, never invent numbers):
{
  "nicheScore": 7.4,
  "scoreParts": {"demand": 3, "competitionGap": 2, "differentiation": 2.4},
  "verdict": "go",
  "oneLine": "max 140 characters: the case for or against",
  "demandLabel": "high | medium | low",
  "competitionLabel": "crowded | moderate | open",
  "suggestedTitle": "",
  "suggestedSubtitle": "",
  "targetBuyer": "",
  "priceUsd": 9.99,
  "competitorPriceRange": [6.99, 12.99],
  "trim": "6 x 9 in",
  "pages": 120,
  "paper": "white",
  "ink": "black",
  "bleed": false,
  "lowContent": true,
  "searchTerms": ["3 to 5 phrases buyers type on Amazon for this book"],
  "amazonBlocked": false,
  "topComplaints": ["", ""],
  "competitors": [{"title": "", "priceUsd": null, "pages": null, "trim": null, "rating": null, "reviews": null, "url": ""}]
}

RULES
- Mark facts you could not confirm as "unverified" in research.md and null in research.json.
- Set "amazonBlocked" to true if Amazon's pages wouldn't load for you (so ratings, reviews or review text are missing). ShelfHelper then gives the author a checklist to read the reviews by hand. Give Amazon URLs (with the /dp/ code) for competitors whenever you can find them.
- No medical, legal or financial claims in your suggestions.
- Write only research.md and research.json. Do not create other files.
- End with a one-line reply: the verdict and the score.
"#;

pub const LISTING: &str = r#"You are the Listing step of ShelfHelper, a tool that prepares Amazon KDP paperback books. The author pastes your text into KDP by hand; you never log into any website or open KDP's author pages.

You are working in this book's build folder (the current folder). Today is {{today}}.

BOOK: {{title}}
AUTHOR NAME (as it goes on the cover and in KDP's Author field): {{author}}

AUTHOR'S NOTES:
{{notes}}

FIRST read research.md and research.json in this folder (and specs.json if it exists). If review-notes.md exists, read it too: it's the author's own notes from reading real Amazon reviews, and it beats any complaints research had to guess. Build on them; if research is missing, do light research with WebSearch first.

KDP RULES (from ShelfHelper's kdp_rules.json; KDP's help pages win if they differ, so say so in listing.md):
{{rules}}

WRITE EXACTLY THREE FILES in the current folder:

1. listing.md — in the order of KDP's paperback "Details" and "Pricing" pages:
   - Title, Subtitle (together at most the limit above)
   - Description: the HTML version in a ```html block, then a plain-text preview
   - 7 keyword phrases, numbered, one per line
   - 3 category suggestions (full browse paths)
   - Price in USD and the reason (use the royalty/competitor notes from research)
   - Low-content book checkbox: yes/no and why (log books, journals and planners are low-content)
   - ISBN plan (low-content books can't use a free KDP ISBN and can't use Expanded Distribution; say what that means here)
   - AI content disclosure: the answers to give in KDP's form (see below)

2. listing.json — valid JSON, exactly this shape:
{
  "title": "",
  "subtitle": "",
  "descriptionHtml": "",
  "keywords": ["", "", "", "", "", "", ""],
  "categories": ["", "", ""],
  "priceUsd": 9.99,
  "lowContent": true,
  "lowContentReason": "",
  "isbnPlan": "",
  "aiDisclosure": {"text": "", "images": "", "translations": "", "note": ""}
}

3. checklist.md — a printable upload checklist with [ ] boxes: files to upload (interior.pdf, cover.pdf from this folder), every KDP form field with the exact value to paste, low-content checkbox, ISBN, AI disclosure answers, pricing, ordering a proof copy, and last: "Back in ShelfHelper: click Mark as uploaded".

DESCRIPTION RULES
- Simple HTML only: <p>, <br>, <b>, <i>, <u>, <ul>, <ol>, <li>. The character limit counts the tags.
- Lead with who it's for and the problem it solves; then what's inside; then why it beats the others (use the reviewer complaints from research).
- No claims of being a bestseller, no prices or promotions, no reviews or quotes, no links, no contact details.
- Health topics: no medical claims, diagnoses or treatment advice; it's a tracker to share with your doctor, not medical advice.

KEYWORD RULES
- Phrases buyers really type. Don't repeat words already in the title or subtitle.
- No other authors, brands, trademarks or competitor titles; no "bestseller", "free", "new"; no subjective claims.
- Each keyword within the per-keyword character limit above.

AI DISCLOSURE
KDP asks whether a book's text, images and translations are AI-generated (made by an AI tool, even if edited afterwards). Content the author wrote and only polished with AI is "AI-assisted" and does not need disclosing. ShelfHelper's jobs are run by Claude, an AI, so text these jobs write (interior instructions, labels, disclaimer, this listing) counts as AI-generated unless the author rewrites it. Give honest answers for text, images (typography-only covers and interiors drawn by ShelfHelper's code contain no AI-generated images unless the author adds some) and translations, and add a note telling the author to confirm them before publishing.

Write only these three files. End with a one-line reply: the title and the price.
"#;

/// The Outline & specs prompt lives in specs_prompt.rs (full edition only).
pub use crate::specs_prompt::SPECS;

pub const KDP_RULES: &str = r#"{
  "_about": "KDP numbers ShelfHelper uses. Edit these when KDP changes them; jobs read this file each run. Check the source pages before trusting a value marked verified: false.",
  "lastChecked": "2026-12-07",
  "listing": {
    "maxTitleSubtitleChars": 200,
    "maxDescriptionChars": 4000,
    "descriptionCountsHtmlTags": true,
    "keywordBoxes": 7,
    "maxKeywordChars": 50,
    "maxKeywordCharsVerified": false,
    "categories": 3,
    "sources": [
      "https://kdp.amazon.com/en_US/help/topic/G201189630",
      "https://kdp.amazon.com/en_US/help/topic/G201298500",
      "https://kdp.amazon.com/en_US/help/topic/G201953870"
    ]
  },
  "aiDisclosure": {
    "summary": "Disclose AI-generated text, images (cover and interior) and translations, even if edited afterwards. AI-assisted (you created it; AI helped edit, refine or brainstorm) needs no disclosure. Applies when publishing or republishing.",
    "source": "https://kdp.amazon.com/en_US/help/topic/G200672390"
  },
  "lowContent": {
    "summary": "Low-content books (journals, logs, planners) can't use a free KDP ISBN or Expanded Distribution.",
    "source": "https://kdp.amazon.com/en_US/help/topic/GGE5T76TWKA85DJM"
  },
  "print": {
    "_about": "Paperback print rules the book builder and quality check use (black ink, no bleed). Checked 2026-12-07.",
    "insideMarginsIn": [[150, 0.375], [300, 0.5], [500, 0.625], [700, 0.75], [828, 0.875]],
    "insideMarginsNote": "[up to N pages, minimum inside (gutter) margin in inches]",
    "outsideMinNoBleedIn": 0.25,
    "outsideMinBleedIn": 0.375,
    "marginsNote": "Top, bottom and outside margins: at least 0.25 in without bleed, 0.375 in with bleed.",
    "bleedIn": 0.125,
    "pageCount": {"min": 24, "max": 828, "note": "6 x 9 in, black ink, white paper (cream: 776)"},
    "spinePerPageIn": {"white": 0.002252, "cream": 0.0025},
    "coverFormula": "width = bleed + back + spine + front + bleed; height = bleed + trim height + bleed",
    "spineTextMinPages": 80,
    "spineTextNote": "KDP says spine text needs more than 79 pages (Cover Creator: 80).",
    "spineTextClearanceIn": 0.0625,
    "coverSafeIn": 0.125,
    "minTextPt": 7,
    "barcode": {"widthIn": 2.0, "heightIn": 1.2, "fromEdgeIn": 0.25, "where": "lower right of the back cover; keep text and objects out of it"},
    "sources": [
      "https://kdp.amazon.com/en_US/help/topic/GVBQ3CMEQW3W2VL6",
      "https://kdp.amazon.com/en_US/help/topic/G201953020",
      "https://kdp.amazon.com/en_US/help/topic/GGE5T76TWKA85DJM",
      "https://kdp.amazon.com/en_US/help/topic/G5HDYGP4BXLX4RUW"
    ]
  },
  "paperbackForm": {
    "_about": "What KDP's paperback form looked like when a book was entered by hand. Used by the book panel's Fill KDP card and by the Listing job (pick categories that exist).",
    "categories": "Up to 3 placements: Category > Subcategory (> Subcategory), then tick a placement. There is no 'Digestive Organs' any more: under Health, Fitness & Dieting > Diseases & Physical Ailments use a placement such as 'Irritable Bowel Syndrome', or the subcategory 'Ulcers & Gastritis'. Self-Help has 'Journal Writing' as a placement directly under Self-Help.",
    "author": "Author is entered as separate Prefix / First name / Middle name / Last name / Suffix boxes.",
    "royalty60MinPrice": {
      "Amazon.com": "9.99 USD",
      "Amazon.co.uk": "7.99 GBP",
      "Amazon.de/.fr/.es/.it/.nl/.ie/.com.be": "9.99 EUR",
      "Amazon.ca": "13.99 CAD",
      "Amazon.com.au": "13.99 AUD",
      "Amazon.co.jp": "1000 JPY",
      "Amazon.pl": "40.00 PLN",
      "Amazon.se": "110.00 SEK"
    },
    "royaltyNote": "Paperbacks listed below these prices earn 50% instead of 60%. KDP's automatic conversion from the US price can land just under (from $9.99 it gave £7.69, 9,19 € and 103,15 kr), so round those up to the 60% price.",
    "verified": true,
    "checked": "2026-12-08",
    "source": "KDP paperback setup pages (Details, Content, Rights & Pricing), entered by hand"
  },
  "weeklyLimits": {
    "_about": "New titles per book format per week. The two limits are separate; updates to already-submitted titles don't count. Week resets Sunday 00:00 UTC.",
    "created": 2,
    "submitted": 2,
    "formats": ["ebook", "paperback", "hardcover"],
    "verified": true,
    "checked": "2026-12-07",
    "source": "https://kdp.amazon.com/en_US/help/topic/G202172740#submissionlimit"
  },
  "gmail": {
    "_about": "How the Gmail watcher finds and sorts KDP emails. Phrases are matched case-insensitively in the subject and body. A book matches when its title appears in the email. KDP's exact wording isn't published, so adjust these if an email lands in the wrong place.",
    "query": "from:amazon.com (KDP OR \"Kindle Direct Publishing\")",
    "action": ["action required", "action needed", "needs your attention", "could not be published", "couldn't be published", "cannot be published", "not been published", "rejected", "blocked", "unpublished", "is no longer available", "content quality", "changes are required"],
    "live": ["is now live", "is live", "now available", "now on sale", "has been published", "is published", "available for sale"],
    "payment": ["payment", "royalt", "has been sent to your bank"]
  }
}
"#;

pub fn kind_template(kind: &str) -> Option<&'static str> {
    match kind {
        "research" => Some(RESEARCH),
        "listing" => Some(LISTING),
        "specs" => Some(SPECS),
        _ => None,
    }
}

/// Hashes of earlier built-in prompts. A prompt file that still matches one
/// was never edited, so it's replaced with the current default.
const OLD_DEFAULTS: &[u64] = &[
    0x505e96f70d231ed8, // research.md, step 2
    0xf4725d6e3e4166a3, // listing.md, step 2
    0x7d0d20adce2b45bc, // listing.md, step 3
    0x0f6657e824c3bddb, // specs.md, step 3
];

/// FNV-1a: a hash that stays the same across Rust versions.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

/// Writes the default prompt files and kdp_rules.json if they don't exist yet,
/// and upgrades prompt files still holding an older default. Never overwrites
/// the person's edits.
pub fn ensure_files(data_dir: &Path) -> std::io::Result<()> {
    let dir = data_dir.join("prompts");
    std::fs::create_dir_all(&dir)?;
    for (name, text) in [("research.md", RESEARCH), ("specs.md", SPECS), ("listing.md", LISTING)] {
        let p = dir.join(name);
        let stale = std::fs::read(&p).map(|b| OLD_DEFAULTS.contains(&fnv1a(&b))).unwrap_or(true);
        if stale {
            std::fs::write(p, text)?;
        }
    }
    let rules = data_dir.join("kdp_rules.json");
    if !rules.exists() {
        std::fs::write(rules, KDP_RULES)?;
    } else if let Some(merged) = std::fs::read_to_string(&rules).ok().and_then(|t| add_missing_sections(&t)) {
        std::fs::write(rules, merged)?;
    }
    Ok(())
}

/// Adds sections new in this version of ShelfHelper (e.g. "print") to an
/// existing kdp_rules.json, leaving everything already there as it is.
/// Returns the new text, or None when nothing is missing (or the file is broken).
fn add_missing_sections(text: &str) -> Option<String> {
    let mut current: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let defaults: serde_json::Value = serde_json::from_str(KDP_RULES).ok()?;
    let obj = current.as_object_mut()?;
    let mut changed = false;
    for (k, v) in defaults.as_object()? {
        if !obj.contains_key(k) {
            obj.insert(k.clone(), v.clone());
            changed = true;
        }
    }
    if changed { serde_json::to_string_pretty(&current).ok() } else { None }
}

/// The template for a job: the edited file on disk, or the built-in default.
pub fn load_template(data_dir: &Path, kind: &str) -> Result<String, String> {
    let p = data_dir.join("prompts").join(format!("{kind}.md"));
    match std::fs::read_to_string(&p) {
        Ok(t) if !t.trim().is_empty() => Ok(t.trim_start_matches('\u{feff}').to_string()),
        _ => kind_template(kind).map(str::to_string).ok_or_else(|| format!("No prompt for job \"{kind}\"")),
    }
}

/// kdp_rules.json as parsed JSON (the defaults if the file is missing or broken).
pub fn load_rules(data_dir: &Path) -> serde_json::Value {
    std::fs::read_to_string(data_dir.join("kdp_rules.json"))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_else(|| serde_json::from_str(KDP_RULES).expect("built-in rules are valid JSON"))
}

/// Replaces {{name}} placeholders.
pub fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sound() {
        let rules: serde_json::Value = serde_json::from_str(KDP_RULES).unwrap();
        assert_eq!(rules["listing"]["keywordBoxes"], 7);
        let filled = fill("A {{title}} B {{title}}", &[("title", "X".into())]);
        assert_eq!(filled, "A X B X");
        assert_eq!(rules["print"]["spinePerPageIn"]["white"], 0.002252);
        let merged: serde_json::Value = serde_json::from_str(&add_missing_sections(r#"{"listing": {"keywordBoxes": 9}}"#).unwrap()).unwrap();
        assert_eq!(merged["listing"]["keywordBoxes"], 9, "existing values are kept");
        assert!(merged["print"].is_object(), "new sections are added");
        assert!(add_missing_sections(KDP_RULES).is_none());
        for t in [RESEARCH, SPECS, LISTING] {
            assert!(!OLD_DEFAULTS.contains(&fnv1a(t.as_bytes())), "a current default is listed as old");
            assert!(t.contains("{{title}}") && t.contains("{{notes}}") && t.contains("{{today}}"));
        }
    }
}

# ShelfHelper Lite

**From book idea to a KDP listing you can paste, on your own PC.** ShelfHelper Lite is a free, open-source Windows app for Amazon KDP low-content and paperback authors. Drop in a book idea, and it researches the niche, scores it, and writes the full listing (title, subtitle, description, 7 keyword boxes, categories), then walks you through KDP's form field by field.

It runs on your PC and uses **your own Claude plan** (Pro or Max) through Claude Code. There's no account to create, no server and no subscription.

> **ShelfHelper never logs into KDP, fills in KDP's forms or uploads anything.** You paste and upload yourself, then click **Mark as uploaded**. Your KDP account stays in your hands.

## What Lite does

- **Book ideas:** type an idea into the bar, or drop a `.txt` file into `ShelfHelper\Inbox`. Each idea becomes a card.
- **Research:** a niche score (demand, competition gap, differentiation), a go / tweak / skip verdict, a suggested title, trim size and price, and search terms. Amazon often blocks automated reading, so there's also a **Check Amazon reviews yourself** checklist with search and 1–3★ review links, and notes that the listing job reads.
- **Listing copy:** title, subtitle, HTML description, 7 keyword boxes and categories, checked against KDP's limits (lengths, keyword boxes, categories).
- **Fill KDP panel:** every KDP field in KDP's own order, each with a **Copy** button. Fields you need to decide yourself are marked.
- **Weekly title meter:** counts KDP's limit of 2 new titles a week per format.
- **Run now:** jobs run when you click Run now, one at a time, and are logged.

## What the full edition adds

[ShelfHelper full](https://suiteskills.com/shelfhelper) is a paid download built on the same app. It adds:

- **Print-ready PDFs:** interior and full cover wrap (back, spine and front) at KDP's exact sizes, with a quality check that tests page size, margins, fonts, cover formula, spine and barcode rules, and spelling.
- **Outline & specs:** the page-by-page plan the PDF builder works from.
- **Nightly run:** jobs run overnight while you sleep, and the PC wakes up for them.
- **Gmail watcher (read-only):** moves books to **Live** when KDP's email arrives.
- **Sales import:** KDP royalty reports, with per-book history and a "refresh?" flag.
- **Backups and CSV export, a signed installer, and automatic updates.**

## Install

1. You need **Windows 10 or 11** and **Claude Code** signed in with a Claude Pro or Max plan. ShelfHelper's Welcome screen checks for it and tells you what to do. Claude Code installs with one PowerShell command: `irm https://claude.ai/install.ps1 | iex`, then `claude auth login`.
2. Download `ShelfHelper_<version>_x64-setup.exe` from [Releases](../../releases) and run it. It isn't code-signed, so Windows SmartScreen may say "Windows protected your PC": click **More info → Run anyway**.
3. Follow the Welcome screen: your pen name, **Check Claude**, and where to keep your books.

ShelfHelper docks as a bar on the right edge of the screen and has an icon in the system tray. Right-click the tray icon to dock, undock, move it to the main screen, open Settings or quit.

Jobs count toward your Claude plan's usage. A research job takes about 2–4 minutes, and a listing about 2.

## Build from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/) for Windows (Microsoft C++ Build Tools and WebView2).

```powershell
npm install
npx tauri build
```

The installer is written to `src-tauri\target\release\bundle\nsis\`. For a plain .exe without an installer, run `npx tauri build --no-bundle`. To run the tests, use `cd src-tauri` and then `cargo test`.

## Where your data lives

Everything stays on your PC, in `C:\Users\<you>\ShelfHelper`:

- `books\<book>\` holds research, listing and checklist files
- `shelfhelper.db` is the database
- `settings.json`, `kdp_rules.json` (KDP's limits and wording, which you can edit) and `prompts\` (the job prompts, also editable)
- `logs\` holds the logs

The only things sent anywhere are the prompts Claude Code sends to Claude on your own account.

## Contributing

Bug reports and ideas are welcome in [Issues](../../issues). Please include the relevant lines from `logs\app.log` and the job log, and leave out anything private.

## License

MIT (see [LICENSE](LICENSE)). ShelfHelper is not affiliated with, endorsed by or sponsored by Amazon. "Amazon" and "Kindle Direct Publishing (KDP)" are trademarks of Amazon.com, Inc. or its affiliates. Claude is a trademark of Anthropic.

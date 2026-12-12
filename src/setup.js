// The first-run setup screen. Text goes in with textContent only.

const { invoke } = window.__TAURI__.core;
const { getCurrentWindow } = window.__TAURI__.window;

const $ = (id) => document.getElementById(id);
let page = null;
let lite = false;
// The open-source Lite build (no license check at all), not the full app without a key.
let liteBuild = false;

window.addEventListener("error", (e) => invoke("log_ui", { message: `setup: ${e.message}` }).catch(() => {}));
window.addEventListener("unhandledrejection", (e) => invoke("log_ui", { message: `setup: ${e.reason}` }).catch(() => {}));

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function say(text, isError = false) {
  $("msg").textContent = text;
  $("msg").className = isError ? "error" : "hint";
}

function drawTools(t) {
  const list = $("tools");
  list.textContent = "";
  const row = (ok, text) => {
    const li = el("li", ok ? "ok" : "todo");
    li.appendChild(el("span", "mark", ok ? "✓" : "○"));
    li.appendChild(el("span", "", text));
    list.appendChild(li);
  };
  if (liteBuild) {
    row(false, "This is ShelfHelper Lite: ideas, research, listings and the Fill KDP panel. Print-ready PDFs, the nightly run, the Gmail watcher and sales import are in ShelfHelper full (suiteskills.com/shelfhelper).");
    return;
  }
  const pdfReady = !!t.python && t.pdfPackages;
  row(pdfReady, pdfReady
    ? "PDF builder is ready."
    : "PDF builder isn't set up yet. Research and listings work without it; books need it for their PDFs.");
  if (!pdfReady && !lite) {
    const li = el("li", "todo");
    li.appendChild(el("span", "mark", ""));
    const btn = el("button", "", "Set up PDF builder (about 180 MB download)");
    btn.type = "button";
    const note = el("span", "hint", "");
    btn.addEventListener("click", () => setUpPdf(btn, note));
    li.appendChild(btn);
    li.appendChild(note);
    list.appendChild(li);
  }
  row(t.googleClient, t.googleClient
    ? "Google sign-in file found (for the Gmail watcher)."
    : "Gmail watcher not set up (optional).");
}

async function setUpPdf(btn, note) {
  btn.disabled = true;
  try {
    await invoke("pdf_install");
  } catch (e) {
    note.textContent = String(e);
    btn.disabled = false;
    return;
  }
  const poll = async () => {
    const p = await invoke("pdf_status");
    if (p.progress.running) {
      note.textContent = p.progress.step;
      setTimeout(poll, 1500);
    } else if (p.progress.error) {
      note.textContent = p.progress.error;
      note.className = "error";
      btn.disabled = false;
      btn.textContent = "Try again";
    } else {
      note.textContent = "Set up and tested.";
      btn.remove();
    }
  };
  poll();
}

async function checkData() {
  const folder = $("dataFolder").value.trim();
  const note = $("data-note");
  note.className = "hint";
  if (!folder) {
    note.textContent = "";
    return;
  }
  const same = folder.toLowerCase() === page.dataDir.toLowerCase();
  try {
    const warning = same ? null : await invoke("check_data_folder", { folder });
    if (warning) {
      note.textContent = warning;
      note.className = "hint warn-text";
    } else {
      note.textContent = same
        ? "A local folder that isn't synced by OneDrive is safest. The Backups setting makes copies for you."
        : "ShelfHelper will restart to use this folder when you click Finish.";
    }
  } catch (e) {
    note.textContent = String(e);
    note.className = "hint error";
  }
}

async function load() {
  page = await invoke("get_setup_page");
  $("version").textContent = `v${page.version}`;
  $("authorName").value = page.settings.authorName || "";
  $("kdpEmail").value = page.settings.kdpEmail || "";
  $("dataFolder").value = page.dataDir;
  const lic = await invoke("license_status");
  lite = lic.edition !== "full";
  liteBuild = lite && lic.state === "off";
  $("lic-box").hidden = !lite || liteBuild;
  $("gmail-box").hidden = liteBuild;
  if (liteBuild) {
    $("intro").textContent = "Drop a book idea in, and ShelfHelper Lite researches the niche and writes the full KDP listing, then walks you through KDP's form field by field. It runs on your PC and uses your own Claude plan.";
  }
  drawTools(page.tools);
  checkData();
  $("authorName").focus();
}

$("check-claude").addEventListener("click", async () => {
  const btn = $("check-claude");
  const out = $("claude-result");
  btn.disabled = true;
  btn.textContent = "Checking… (up to a minute)";
  out.className = "check-result";
  out.textContent = "";
  try {
    const r = await invoke("check_claude");
    out.className = `check-result ${r.status === "ok" ? "ok" : "bad"}`;
    out.appendChild(el("div", "", r.message));
    if (r.version) out.appendChild(el("div", "hint", `${r.version} · ${r.path}`));
  } catch (e) {
    out.className = "check-result bad";
    out.textContent = String(e);
  } finally {
    btn.disabled = false;
    btn.textContent = "Check again";
  }
});

$("pick-data").addEventListener("click", async () => {
  const dir = await invoke("pick_folder", { title: "Folder for ShelfHelper's books and data" }).catch((e) => say(String(e), true));
  if (dir) {
    $("dataFolder").value = dir;
    checkData();
  }
});
$("dataFolder").addEventListener("change", checkData);

$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  $("finish").disabled = true;
  say("Saving…");
  try {
    if (!$("lic-box").hidden && $("licKey").value.trim()) {
      say("Checking the license key…");
      await invoke("license_activate", { key: $("licKey").value });
    }
    const result = await invoke("finish_setup", {
      authorName: $("authorName").value,
      kdpEmail: $("kdpEmail").value,
      dataFolder: $("dataFolder").value,
    });
    if (result === "restarting") say("Restarting ShelfHelper with the new folder…");
  } catch (err) {
    say(String(err), true);
    $("finish").disabled = false;
  }
});

const later = () => invoke("skip_setup").catch((e) => say(String(e), true));
$("later").addEventListener("click", later);
$("close").addEventListener("click", later);
$("gmail-guide").addEventListener("click", () => invoke("open_gmail_setup", { what: "guide" }).catch((e) => say(String(e), true)));

load().catch((e) => say(String(e), true));

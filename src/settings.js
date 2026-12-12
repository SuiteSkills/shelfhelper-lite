// The Settings page. Saves settings.json through the app; text goes in with textContent only.

const { invoke } = window.__TAURI__.core;

// Page errors go to app.log, so a click that silently fails leaves a trace.
window.addEventListener("error", (e) => invoke("log_ui", { message: `settings: ${e.message}` }).catch(() => {}));
window.addEventListener("unhandledrejection", (e) => invoke("log_ui", { message: `settings: ${e.reason}` }).catch(() => {}));
const { getCurrentWindow } = window.__TAURI__.window;

const $ = (id) => document.getElementById(id);
const TEXT = ["authorName", "kdpEmail", "nightlyTime", "claudeModel", "claudePath", "pythonPath", "backupFolder"];
const NUMBERS = ["nightlyMaxJobs", "jobTimeoutMinutes", "inboxPollSeconds", "autoBackupDays", "backupKeep"];
const CHECKS = ["autoResearch"];
let page = null;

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

function size(bytes) {
  return bytes >= 1048576 ? `${(bytes / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function when(s) {
  return new Date(s.replace(" ", "T")).toLocaleString(undefined, { month: "short", day: "numeric", year: "numeric", hour: "numeric", minute: "2-digit" });
}

function fill(p) {
  page = p;
  const s = p.settings;
  for (const k of TEXT) $(k).value = s[k] ?? "";
  for (const k of NUMBERS) $(k).value = s[k] ?? "";
  for (const k of CHECKS) $(k).checked = !!s[k];
  $("version").textContent = `ShelfHelper version ${p.version}`;
  drawStatus();
  $("save").disabled = true;
}

function drawStatus() {
  const p = page;
  const s = p.settings;
  // Gmail
  const g = $("gmail-note");
  if (!p.gmailEmail) {
    g.textContent = "Not connected yet. Optional: the Gmail setup guide walks through it (about 10 minutes, once).";
  } else if (p.gmailEmail.toLowerCase() === s.kdpEmail.toLowerCase()) {
    g.textContent = `Connected as ${p.gmailEmail}.`;
  } else {
    g.textContent = `Connected as ${p.gmailEmail}, which isn't this address. After saving, Disconnect in the footer's Gmail menu and connect again.`;
    g.className = "hint warn-text";
  }
  // Autostart
  $("autostart").checked = p.autostart;
  const a = $("autostart-note");
  a.className = "hint";
  if (p.autostart && !p.autostartHere) {
    a.textContent = "Windows starts a different copy of ShelfHelper. Untick and tick again to use this one.";
    a.className = "hint warn-text";
  } else if (p.autostart) {
    a.textContent = "On. (Windows Settings → Apps → Startup can also switch it off.)";
  } else {
    a.textContent = "Off: start ShelfHelper yourself.";
  }
  // Backups
  $("backup-where").textContent = `Saving to ${p.backupDir}`;
  const list = $("backups");
  list.textContent = "";
  if (!p.backups.length) {
    list.appendChild(el("li", "hint", s.autoBackupDays ? "No backups yet: the first one is made a minute after ShelfHelper starts." : "No backups yet."));
  }
  for (const b of p.backups) {
    const li = el("li");
    li.append(el("span", "", when(b.madeAt)), el("span", "hint", size(b.bytes)));
    li.title = b.path;
    list.appendChild(li);
  }
  $("where").textContent = `Data folder: ${p.dataDir} · settings.json lives there too.`;
}

function collect() {
  const s = { ...page.settings };
  for (const k of TEXT) s[k] = $(k).value.trim();
  for (const k of NUMBERS) s[k] = Math.round(Number($(k).value) || 0);
  for (const k of CHECKS) s[k] = $(k).checked;
  return s;
}

async function load() {
  try {
    fill(await invoke("get_settings_page"));
  } catch (e) {
    say(String(e), true);
  }
}

$("form").addEventListener("input", (e) => {
  if (e.target.id === "autostart" || e.target.id === "lic-key") return;
  $("save").disabled = false;
  say("");
});

$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  $("save").disabled = true;
  say("Saving…");
  try {
    fill(await invoke("save_settings", { settings: collect() }));
    say("Saved.");
  } catch (err) {
    $("save").disabled = false;
    say(String(err), true);
  }
});

$("autostart").addEventListener("change", async () => {
  const enabled = $("autostart").checked;
  try {
    const p = await invoke("set_autostart", { enabled });
    page.autostart = p.autostart;
    page.autostartHere = p.autostartHere;
    drawStatus();
    say(enabled ? "ShelfHelper will start when you sign in to Windows." : "ShelfHelper won't start with Windows.");
  } catch (err) {
    $("autostart").checked = !enabled;
    say(String(err), true);
  }
});

$("pick-backup").addEventListener("click", async () => {
  const dir = await invoke("pick_folder", { title: "Folder for ShelfHelper backups" }).catch((e) => say(String(e), true));
  if (dir) {
    $("backupFolder").value = dir;
    $("save").disabled = false;
    say("Click Save to use this folder.");
  }
});

$("backup-now").addEventListener("click", async () => {
  if (!$("save").disabled) return say("Save your changes first.", true);
  $("backup-now").disabled = true;
  say("Backing up…");
  try {
    const p = await invoke("backup_now");
    page.backups = p.backups;
    page.backupDir = p.backupDir;
    drawStatus();
    say(`Backed up: ${p.backups[0]?.fileName ?? "done"}.`);
  } catch (err) {
    say(`Backup failed: ${err}`, true);
  }
  $("backup-now").disabled = false;
});

$("open-backups").addEventListener("click", () => invoke("open_backup_folder").catch((e) => say(String(e), true)));

$("export").addEventListener("click", async () => {
  try {
    const files = await invoke("export_csv");
    if (files) say(`Exported ${files.length} files (opened the folder).`);
  } catch (err) {
    say(`Export failed: ${err}`, true);
  }
});

// ---------- updates ----------

function drawUpdate(u) {
  const out = $("upd-status");
  out.textContent = "";
  out.className = "check-result";
  const line = (t, c = "") => out.appendChild(el("div", c, t));
  if (u.installing) {
    line("Downloading and installing the update. ShelfHelper closes and opens again by itself.");
  } else if (u.error) {
    out.className = "check-result bad";
    line(u.error);
  } else if (u.available) {
    out.className = "check-result ok";
    line(`ShelfHelper ${u.available} is available (you have ${u.current}).`);
    if (u.notes) line(u.notes, "hint");
  } else if (u.checkedAt) {
    line(`You have the newest version (${u.current}).`);
  }
  if (u.checkedAt) line(`Checked ${when(u.checkedAt)}. ShelfHelper also checks once a day.`, "hint");
  $("upd-install").hidden = !u.available || u.installing;
  $("upd-check").disabled = u.installing;
}

$("upd-check").addEventListener("click", async () => {
  const b = $("upd-check");
  b.disabled = true;
  b.textContent = "Checking…";
  try {
    drawUpdate(await invoke("update_check"));
  } finally {
    b.disabled = false;
    b.textContent = "Check for updates";
  }
});
$("upd-install").addEventListener("click", async () => {
  $("upd-install").disabled = true;
  try {
    await invoke("update_install");
  } catch (e) {
    say(String(e), true);
    $("upd-install").disabled = false;
  }
});
window.__TAURI__.event.listen("update-changed", () => invoke("update_status").then(drawUpdate));
invoke("update_status").then(drawUpdate);

// ---------- license ----------

function drawLicense(l) {
  $("edition").textContent = l.edition === "full" ? "full" : "Lite";
  $("edition").className = `count ${l.edition === "full" ? "good" : ""}`;
  const out = $("lic-status");
  out.textContent = "";
  out.className = `check-result ${["ok", "off"].includes(l.state) ? "ok" : l.state === "none" ? "" : "bad"}`;
  out.appendChild(el("div", "", l.message));
  if (l.key) out.appendChild(el("div", "hint", `Key ${l.key}${l.email ? ` · ${l.email}` : ""}${l.lastOkAt ? ` · checked ${new Date(l.lastOkAt).toLocaleString(undefined, { month: "short", day: "numeric", year: "numeric", hour: "numeric", minute: "2-digit" })}` : ""}`));
  const off = l.state === "off";
  $("lic-enter").hidden = off || l.state === "ok" || l.state === "grace";
  $("lic-buy").hidden = l.edition === "full";
  $("lic-check").hidden = off || !l.key;
  $("lic-remove").hidden = off || !l.key;
  // The open-source Lite build has no Gmail, PDF builder or backups at all.
  const liteBuild = l.edition === "lite" && off;
  for (const id of ["gmail-card", "pdf-card", "backup-card"]) $(id).hidden = liteBuild;
}

async function licenseCall(cmd, args, busyBtn) {
  const label = busyBtn?.textContent;
  if (busyBtn) {
    busyBtn.disabled = true;
    busyBtn.textContent = "Checking…";
  }
  try {
    drawLicense(await invoke(cmd, args));
    if (cmd === "license_activate") say("Unlocked. Thank you!");
  } catch (e) {
    say(String(e), true);
  } finally {
    if (busyBtn) {
      busyBtn.disabled = false;
      busyBtn.textContent = label;
    }
  }
}

$("lic-activate").addEventListener("click", () => licenseCall("license_activate", { key: $("lic-key").value }, $("lic-activate")));
$("lic-key").addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    $("lic-activate").click();
  }
});
$("lic-check").addEventListener("click", () => licenseCall("license_check_now", {}, $("lic-check")));
$("lic-remove").addEventListener("click", () => licenseCall("license_remove", {}));
$("lic-buy").addEventListener("click", () => invoke("open_buy_page").catch((e) => say(String(e), true)));
invoke("license_status").then(drawLicense);

// ---------- PDF builder ----------

let pdfTimer = null;

async function drawPdf() {
  let p;
  try {
    p = await invoke("pdf_status");
  } catch (e) {
    $("pdf-status").textContent = String(e);
    return;
  }
  const out = $("pdf-status");
  const btn = $("pdf-install");
  out.textContent = "";
  const line = (text, cls = "") => out.appendChild(el("div", cls, text));
  if (p.progress.running) {
    out.className = "check-result";
    line(p.progress.step || "Working…");
    line("You can close this window; setup carries on. Takes about 1–5 minutes, depending on your connection.", "hint");
    btn.disabled = true;
    btn.textContent = "Setting up…";
    if (!pdfTimer) pdfTimer = setTimeout(() => { pdfTimer = null; drawPdf(); }, 1500);
    return;
  }
  btn.disabled = false;
  const s = p.status;
  if (p.progress.error) {
    out.className = "check-result bad";
    line(p.progress.error);
  } else if (s.ready) {
    out.className = "check-result ok";
    line(p.progress.finished ? "Set up and tested. Books can be built now." : "Ready.");
  } else {
    out.className = "check-result bad";
    line(!s.python ? "Not set up yet." : !s.packages ? "Python packages are missing." : "The PDF browser is missing.");
  }
  if (s.installed) line(s.installed, "hint");
  else if (s.python) line(`${s.ownPython ? "ShelfHelper's own Python" : "Python on this PC"}: ${s.python}`, "hint");
  btn.textContent = s.ready ? "Reinstall PDF builder" : "Set up PDF builder";
}

$("pdf-install").addEventListener("click", async () => {
  try {
    await invoke("pdf_install");
  } catch (e) {
    say(String(e), true);
  }
  drawPdf();
});
window.__TAURI__.event.listen("pdf-setup", () => drawPdf());
drawPdf();

$("gmail-guide").addEventListener("click", () => invoke("open_gmail_setup", { what: "guide" }).catch((e) => say(String(e), true)));
$("gmail-client").addEventListener("click", async () => {
  try {
    const id = await invoke("gmail_choose_client");
    if (id) say(`Google client file saved (client ${id}…). Connect from the guide or the bar's footer.`);
  } catch (e) {
    say(String(e), true);
  }
});
$("run-setup").addEventListener("click", () => invoke("open_setup").catch((e) => say(String(e), true)));
$("close").addEventListener("click", () => getCurrentWindow().close());
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") getCurrentWindow().close();
});

load();

// The ShelfHelper bar. Asks the Rust side for data (`invoke`) and draws it.
// All text is inserted with textContent, never as HTML.

const { invoke } = window.__TAURI__.core;

// Page errors go to app.log, so a click that silently fails leaves a trace.
window.addEventListener("error", (e) => invoke("log_ui", { message: `bar: ${e.message}` }).catch(() => {}));
window.addEventListener("unhandledrejection", (e) => invoke("log_ui", { message: `bar: ${e.reason}` }).catch(() => {}));
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
let overview = null;
let selectedId = null;

// Stages listed as foldable groups (closed unless they hold something urgent).
const FOLDED = new Set(["parked"]);

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** "2026-12-07 09:15:00" (local time from the database) → Date */
function parseLocal(s) {
  return new Date(s.replace(" ", "T"));
}

function ago(s) {
  const mins = Math.round((Date.now() - parseLocal(s)) / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.round(mins / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.round(hours / 24);
  return days === 1 ? "yesterday" : `${days} days ago`;
}

function showStatus(message, isError = true) {
  $("status-row").hidden = false;
  $("status").textContent = message;
  $("status").className = isError ? "error" : "";
}

// ---------- drawing ----------

/** The newest job of a kind for a book (or undefined). */
function jobFor(bookId, kind) {
  return overview.jobs.find((j) => j.bookId === bookId && j.kind === kind);
}

/** "waits for 3:00 AM" / "waits (nightly run is off)" */
function waitText() {
  return overview.nightly.installed ? `waits for ${nightlyTimeLabel()}` : "waiting · nightly run is off";
}

function nightlyTimeLabel() {
  const [h, m] = overview.nightlyTime.split(":").map(Number);
  const d = new Date();
  d.setHours(h, m, 0, 0);
  return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function scoreText(b) {
  if (b.nicheScore == null && !b.verdict) return "";
  const score = b.nicheScore != null ? b.nicheScore.toFixed(1) : "–";
  return `${score} ${b.verdict}`.trim();
}

const BUILD_JOBS = [["specs", "specs"], ["build", "PDF build"], ["listing", "listing"]];

/** The Building job to show on a card: running first, then failed, then waiting. */
function buildingJob(b) {
  const jobs = BUILD_JOBS.map(([k, name]) => [jobFor(b.id, k), name]).filter(([j]) => j);
  for (const st of ["running", "failed", "queued"]) {
    const hit = jobs.find(([j]) => j.status === st);
    if (hit) return hit;
  }
  return [undefined, ""];
}

function cardSub(b) {
  const research = jobFor(b.id, "research");
  const jobLine = (job, name) => {
    if (!job) return null;
    if (job.status === "queued") return `${name} ${waitText()}`;
    if (job.status === "running") return `${name} running since ${ago(job.startedAt)}`;
    if (job.status === "failed") return `${name} failed · open to see why`;
    if (job.status === "cancelled") return `${name} cancelled`;
    return null;
  };
  switch (b.stage) {
    case "inbox":
      return jobLine(research, "research") || `added ${ago(b.createdAt)}${b.source === "Inbox file" ? " · from Inbox file" : ""}`;
    case "researching":
      return jobLine(research, "research") || (b.verdict ? "researched · open to decide" : `${ago(b.stageChangedAt)}`);
    case "building":
      return jobLine(...buildingJob(b)) || (jobFor(b.id, "specs") ? `building since ${ago(b.stageChangedAt)}` : "specs not queued · open the book");
    case "ready":
      return `ready ${ago(b.stageChangedAt)} · upload it, then Mark as uploaded`;
    case "in_review":
      return `uploaded ${ago(b.stageChangedAt)}`;
    case "live":
      return salesText(b);
    case "needs_action":
      return `since ${ago(b.stageChangedAt)}`;
    default:
      return `parked ${ago(b.stageChangedAt)}`;
  }
}

function salesFor(b) {
  return overview.sales.find((s) => s.bookId === b.id);
}

const units = (n) => `${Math.round(n * 100) / 100} sold`;

function salesText(b) {
  const s = salesFor(b);
  if (!s) return overview.lastImport ? "no sales in imported reports" : "import a sales report to see sales";
  const parts = [`${units(s.unitsTotal)} in all`];
  if (s.unitsLastReport) parts.unshift(`${units(s.unitsLastReport)} (last report)`);
  parts.push(`${Math.round(s.units90d * 100) / 100} in 90 days`);
  return parts.join(" · ");
}

function cardTag(b) {
  if (b.stage === "needs_action") return ["action", "bad"];
  if (overview.refresh.includes(b.id)) return ["refresh?", "warn"];
  if (b.stage === "ready") return ["ready", "warn"];
  const job = b.stage === "building" ? buildingJob(b)[0] : jobFor(b.id, "research");
  if (job?.status === "running") return ["running", "run"];
  if (job?.status === "failed") return ["failed", "bad"];
  if (job?.status === "queued") return ["queued", ""];
  const score = scoreText(b);
  if (score && (b.stage === "researching" || b.stage === "inbox" || b.stage === "parked")) {
    return [score, b.verdict === "skip" ? "bad" : b.verdict === "go" ? "good" : "warn"];
  }
  if (b.stage === "inbox") return ["new", ""];
  return ["", ""];
}

function card(b) {
  const li = el("li", "card");
  if (b.id === selectedId) li.classList.add("selected");
  li.title = b.notes ? `${b.title}\n\n${b.notes}` : b.title;
  const top = el("div", "card-top");
  top.appendChild(el("span", "card-title", b.title));
  const [tag, cls] = cardTag(b);
  if (tag) top.appendChild(el("span", `tag ${cls}`, tag));
  li.appendChild(top);
  li.appendChild(el("div", "card-sub", cardSub(b)));
  const mail = overview.mail.find((m) => m.bookId === b.id);
  if (mail && ["in_review", "live", "needs_action", "ready"].includes(b.stage)) {
    const line = el("div", `card-mail ${mail.kind === "action" ? "bad" : mail.kind === "live" ? "good" : ""}`, `✉ ${mail.subject}`);
    line.title = `KDP email, ${mail.receivedAt}:\n${mail.subject}`;
    li.appendChild(line);
  }
  if (overview.refresh.includes(b.id)) {
    li.title += "\n\nNo sales in 90 days: consider a new cover, title, keywords or price.";
  }

  const more = el("button", "icon more", "⋯");
  more.title = "Move to…";
  more.addEventListener("click", (e) => {
    e.stopPropagation();
    const r = more.getBoundingClientRect();
    moveMenu(b, r.right, r.bottom);
  });
  li.appendChild(more);

  li.addEventListener("click", () => {
    selectedId = b.id;
    document.querySelectorAll("li.card.selected").forEach((n) => n.classList.remove("selected"));
    li.classList.add("selected");
    invoke("open_detail", { id: b.id }).catch(showStatus);
  });
  li.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    moveMenu(b, e.clientX, e.clientY);
  });
  return li;
}

function draw() {
  const main = $("pipeline");
  const scroll = main.scrollTop;
  main.textContent = "";
  for (const st of overview.stages) {
    const books = overview.books.filter((b) => b.stage === st.key);
    // "Needs action" only appears when something needs action.
    if (st.key === "needs_action" && books.length === 0) continue;

    const head = el("div", "stage-head");
    head.appendChild(el("span", "", st.label));
    head.appendChild(el("span", "count", String(books.length)));
    const list = el("ul", "cards");
    books.forEach((b) => list.appendChild(card(b)));

    let section;
    if (FOLDED.has(st.key)) {
      section = el("details", `stage ${st.key}`);
      const summary = el("summary");
      summary.appendChild(head);
      section.append(summary, list);
      section.open = sessionStorage.getItem(`open-${st.key}`) === "1";
      section.addEventListener("toggle", () => sessionStorage.setItem(`open-${st.key}`, section.open ? "1" : "0"));
    } else {
      section = el("section", `stage ${st.key}`);
      section.append(head, list);
    }
    if (books.length === 0) section.classList.add("empty");
    main.appendChild(section);
  }
  main.scrollTop = scroll;

  const active = overview.books.filter((b) => b.stage !== "parked" && b.stage !== "live").length;
  const bad = overview.books.filter((b) => b.stage === "needs_action").length;
  $("strip-total").textContent = String(active);
  $("strip-bad").textContent = bad ? `${bad}!` : "";

  drawSlots();
  drawFooter();

  const reset = new Date(overview.weekResetsAt);
  const local = reset.toLocaleString(undefined, { weekday: "short", hour: "numeric", minute: "2-digit", timeZoneName: "short" });
  $("reset").textContent = `Resets ${local} (Sun 00:00 UTC)`;

  const n = overview.nightly;
  const running = overview.jobs.filter((j) => j.status === "running").length;
  const parts = [];
  if (running) parts.push(`${running} running`);
  parts.push(`${overview.queued} waiting`);
  $("queue-state").textContent = parts.join(" · ");
  const night = $("night-state");
  night.textContent = "";
  if (n.error) {
    night.textContent = "nightly run: couldn't check";
    night.title = n.error;
  } else if (!n.installed) {
    const link = el("span", "link", "set up nightly run");
    link.addEventListener("click", () => setNightly(true));
    night.appendChild(link);
  } else {
    const next = n.nextRun ? new Date(n.nextRun) : null;
    night.textContent = next
      ? `next run ${next.toLocaleString(undefined, { weekday: "short", hour: "numeric", minute: "2-digit" })}`
      : "nightly run on";
    if (!n.pointsHere) {
      night.textContent += " (another copy!)";
      night.title = "The nightly task starts a different copy of ShelfHelper. Use the ⋯ menu → Set up nightly run again.";
    }
  }

  document.body.classList.toggle("collapsed", overview.collapsed);
  document.body.classList.toggle("docked", overview.docked);
  $("lite-tag").hidden = overview.edition !== "lite";
  $("fold").textContent = "»";
}

// ---------- slot meter, Gmail, sales ----------

function drawSlots() {
  const w = overview.slots[0]; // paperback
  if (!w) return;
  $("slot-count").textContent = `created ${w.created}/${w.createdLimit} · submitted ${w.submitted}/${w.submittedLimit}`;
  const used = Math.max(w.created / w.createdLimit, w.submitted / w.submittedLimit);
  const bar = $("slot-bar");
  bar.style.width = `${Math.min(100, Math.round(used * 100))}%`;
  bar.classList.toggle("full", used >= 1);
}

const FORMAT_NAMES = { paperback: "paperback", ebook: "eBook", hardcover: "hardcover" };

function slotsMenu(x, y) {
  const items = [];
  for (const w of overview.slots) {
    items.push({ note: `${FORMAT_NAMES[w.format]}: created ${w.created}/${w.createdLimit} · submitted ${w.submitted}/${w.submittedLimit}` });
  }
  items.push({ note: "Made a title in KDP without ShelfHelper? Log it:" });
  for (const f of ["paperback", "ebook", "hardcover"]) {
    items.push({ label: `+1 ${FORMAT_NAMES[f]} created`, run: () => invoke("log_kdp_title", { format: f, action: "created" }).catch(showStatus) });
    items.push({ label: `+1 ${FORMAT_NAMES[f]} submitted`, run: () => invoke("log_kdp_title", { format: f, action: "submitted" }).catch(showStatus) });
  }
  items.push({
    label: "Undo the last one logged (paperback)",
    run: () => invoke("undo_kdp_title", { format: "paperback" }).then((ok) => !ok && showStatus("Nothing logged by hand this week.", false)).catch(showStatus),
  });
  openMenu(items, x, y);
}

$("slots").addEventListener("click", (e) => {
  e.stopPropagation();
  slotsMenu(e.clientX + 120, e.clientY);
});

function link(text, onClick, title) {
  const a = el("span", "link", text);
  if (title) a.title = title;
  a.addEventListener("click", (e) => {
    e.stopPropagation();
    onClick(e);
  });
  return a;
}

function timeOf(s) {
  const d = parseLocal(s);
  const today = new Date().toDateString() === d.toDateString();
  return today
    ? d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })
    : d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}

function drawFooter() {
  const g = overview.gmail;
  const gs = $("gmail-state");
  gs.textContent = "";
  gs.className = "";
  gs.title = "";
  if (g.checking) {
    gs.textContent = "checking…";
  } else if (!g.email) {
    if (!g.hasClient) {
      gs.appendChild(link("set up", (e) => gmailSetupMenu(e.clientX, e.clientY), "One-time Google setup: opens the guide"));
    } else {
      gs.appendChild(link("connect", gmailConnect, `Sign in to ${g.watch} with Google (read-only)`));
    }
  } else {
    const text = g.error ? `error · ${timeOf(g.lastCheck)}` : g.lastCheck ? `${timeOf(g.lastCheck)} · ${g.lastResult}` : "connected · not checked yet";
    gs.appendChild(link(text, (e) => gmailMenu(e.clientX, e.clientY)));
    gs.title = g.error ? `${g.error}\n\nClick for options.` : `Connected as ${g.email} (read-only). Checks every 30 minutes. Click for options.`;
    if (g.error) gs.className = "error";
  }

  const ss = $("sales-state");
  ss.textContent = "";
  const li = overview.lastImport;
  if (li) {
    ss.append(`${timeOf(li.importedAt)} · `);
    ss.title = li.fileName;
    ss.appendChild(link("import new", importSales));
  } else {
    ss.appendChild(link("import report", importSales, "The .xlsx you download from kdpreports.amazon.com"));
  }
}

function gmailSetupMenu(x, y) {
  openMenu(
    [
      { note: "One-time Google setup, about 10 minutes:" },
      { label: "Open the Gmail setup guide", run: () => invoke("open_gmail_setup", { what: "guide" }).catch(showStatus) },
      { label: "Choose client file…", run: gmailChooseClient },
    ],
    x + 120,
    y
  );
}

function gmailMenu(x, y) {
  const g = overview.gmail;
  openMenu(
    [
      { note: `Connected: ${g.email} (read-only)` },
      { label: "Check now", run: gmailCheck },
      { label: "Disconnect", run: () => invoke("gmail_disconnect").catch(showStatus) },
    ],
    x + 120,
    y
  );
}

async function gmailChooseClient() {
  try {
    const id = await invoke("gmail_choose_client");
    if (id) showStatus(`Google client file saved (client ${id}…). Now click Gmail · connect.`, false);
  } catch (e) {
    showStatus(String(e));
  }
}

async function gmailConnect() {
  $("gmail-state").textContent = "finish sign-in in your browser…";
  showStatus("A Google sign-in page opened in your browser. ShelfHelper asks for read-only Gmail access.", false);
  try {
    const email = await invoke("gmail_connect");
    showStatus(`Gmail connected: ${email} (read-only). Checking for KDP emails…`, false);
  } catch (e) {
    showStatus(String(e).replace(/^NO_CLIENT: .*/, "Gmail setup needed: open the Gmail setup guide (Settings → KDP emails, or Gmail · set up in the footer)."));
  }
  refresh();
}

async function gmailCheck() {
  try {
    showStatus(`Gmail: ${await invoke("gmail_check_now")}`, false);
  } catch (e) {
    showStatus(`Gmail check failed: ${e}`);
  }
  refresh();
}

async function importSales() {
  try {
    const r = await invoke("import_sales");
    if (!r) return;
    const months = r.months.length ? ` (${r.months.join(", ")})` : "";
    let msg;
    if (r.rowsSeen === 0) {
      msg = `Imported ${r.fileName}${months}: the report has no sales in it yet`;
    } else {
      msg = `Imported ${r.fileName}${months}: ${r.rowsNew} new or updated rows (${r.rowsSeen} in the file)`;
      if (r.rowsNew === 0) msg += ", nothing changed since the last import";
    }
    if (r.added.length) msg += `. Added as Live: ${r.added.join(", ")}`;
    showStatus(msg + ".", false);
  } catch (e) {
    showStatus(`Import failed: ${e}`);
  }
  refresh();
}

async function setNightly(enabled) {
  $("night-state").textContent = enabled ? "setting up…" : "turning off…";
  try {
    await invoke("set_nightly", { enabled });
    await refresh();
  } catch (e) {
    showStatus(`Nightly run: ${e}`);
    refresh();
  }
}

let lastSig = "";

// Redraws only when something changed (or when forced), so a click isn't
// lost to the 5-second refresh rebuilding the cards under the mouse.
async function refresh(force = false) {
  try {
    const next = await invoke("get_overview");
    const sig = JSON.stringify(next) + Math.floor(Date.now() / 60000); // "5 min ago" texts still tick
    if (force !== true && sig === lastSig) return;
    lastSig = sig;
    overview = next;
    draw();
  } catch (e) {
    showStatus(String(e));
  }
}

// ---------- menus ----------

function openMenu(items, x, y) {
  const menu = $("menu");
  menu.textContent = "";
  for (const it of items) {
    if (it.note) {
      menu.appendChild(el("div", "menu-note", it.note));
      continue;
    }
    const btn = el("button", it.current ? "current" : "", it.label);
    btn.disabled = !!it.current;
    btn.addEventListener("click", () => {
      menu.hidden = true;
      it.run();
    });
    menu.appendChild(btn);
  }
  menu.hidden = false;
  const r = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(x - r.width, window.innerWidth - r.width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, window.innerHeight - r.height - 4))}px`;
}

function moveMenu(b, x, y) {
  const items = [{ note: "Move to" }];
  for (const st of overview.stages) {
    items.push({
      label: st.label,
      current: st.key === b.stage,
      run: () => invoke("set_stage", { id: b.id, stage: st.key }).catch(showStatus),
    });
  }
  openMenu(items, x, y);
}

$("lite-tag").addEventListener("click", () => invoke("open_settings").catch(showStatus));

$("menu-btn").addEventListener("click", (e) => {
  e.stopPropagation();
  const r = $("menu-btn").getBoundingClientRect();
  openMenu(
    [
      overview?.docked
        ? { label: "Undock", run: () => invoke("set_docked", { docked: false }).catch(showStatus) }
        : { label: "Dock to right edge", run: () => invoke("set_docked", { docked: true }).catch(showStatus) },
      overview?.nightly.installed
        ? { label: "Turn off nightly run", run: () => setNightly(false) }
        : { label: `Set up nightly run (${overview ? nightlyTimeLabel() : "3:00 AM"})`, run: () => setNightly(true) },
      { label: "Open data folder", run: () => invoke("open_data_folder", { inbox: false }).catch(showStatus) },
      { label: "Move to main screen", run: () => invoke("move_to_main").catch(showStatus) },
      { label: "Settings…", run: () => invoke("open_settings").catch(showStatus) },
      { label: "Hide to tray", run: () => invoke("hide_window") },
    ],
    r.right,
    r.bottom
  );
});

document.addEventListener("click", (e) => {
  if (!$("menu").contains(e.target)) $("menu").hidden = true;
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") $("menu").hidden = true;
});

// ---------- idea box, folding ----------

$("idea-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const input = $("idea");
  const msg = $("idea-msg");
  try {
    const book = await invoke("add_idea", { title: input.value });
    input.value = "";
    msg.textContent = `Added “${book.title}” to Inbox.`;
    msg.className = "hint";
    setTimeout(resetIdeaHint, 4000);
  } catch (err) {
    msg.textContent = String(err);
    msg.className = "hint error";
    setTimeout(resetIdeaHint, 4000);
  }
});

function resetIdeaHint() {
  const msg = $("idea-msg");
  msg.className = "hint";
  msg.textContent = "or drop a .txt into ";
  const link = el("span", "link", "ShelfHelper\\Inbox");
  link.title = overview?.inboxDir || "";
  link.addEventListener("click", openInbox);
  msg.appendChild(link);
}

function openInbox() {
  invoke("open_data_folder", { inbox: true }).catch(showStatus);
}
$("open-inbox").addEventListener("click", openInbox);

$("fold").addEventListener("click", () => invoke("set_collapsed", { collapsed: true }).catch(showStatus));
$("strip").addEventListener("click", () => invoke("set_collapsed", { collapsed: false }).catch(showStatus));

listen("books-changed", refresh);
listen("layout-changed", () => refresh(true));
// Jobs run in a separate process, so look for changes every few seconds.
setInterval(refresh, 5_000);
refresh();

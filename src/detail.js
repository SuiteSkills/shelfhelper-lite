// The book panel beside the bar. One window, re-used for whichever card was clicked.
// All text is inserted with textContent, never as HTML.

const { invoke } = window.__TAURI__.core;

// Page errors go to app.log, so a click that silently fails leaves a trace.
window.addEventListener("error", (e) => invoke("log_ui", { message: `book panel: ${e.message}` }).catch(() => {}));
window.addEventListener("unhandledrejection", (e) => invoke("log_ui", { message: `book panel: ${e.reason}` }).catch(() => {}));
const { listen } = window.__TAURI__.event;
const { getCurrentWindow } = window.__TAURI__.window;

const $ = (id) => document.getElementById(id);
// The five build steps; `job` = which job fills it (step 3 adds the rest).
const STEPS = [
  { name: "Research", job: "research" },
  { name: "Outline & specs", job: "specs" },
  { name: "Interior PDF", job: "build" },
  { name: "Cover PDF", job: "build" },
  { name: "Listing copy", job: "listing" },
];
const JOB_NAMES = { research: "Research", specs: "Outline & specs", build: "Interior & cover PDFs", listing: "Listing copy" };
const previewCache = new Map(); // "id/name/builtAt" -> data URL
let bookId = null;
let detail = null;
let deleteArmed = null;

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function say(text, isError = false) {
  $("msg").textContent = text;
  $("msg").className = isError ? "error" : "hint";
  $("msg-actions").hidden = true;
  $("msg-actions").textContent = "";
}

function fmt(s) {
  return new Date(s.replace(" ", "T")).toLocaleString(undefined, {
    month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
  });
}

function minutes(ms) {
  if (ms == null) return "";
  const m = ms / 60000;
  return m < 1 ? `${Math.round(ms / 1000)} s` : `${m.toFixed(1)} min`;
}

function kv(parent, key, value) {
  if (value == null || value === "") return;
  const row = el("div", "kv");
  row.append(el("span", "", key), el("span", "", String(value)));
  parent.appendChild(row);
}

const latest = (kind) => detail.jobs.find((j) => j.kind === kind);

// ---------- drawing ----------

async function runJobNow(jobId) {
  try {
    say(await invoke("run_job_now", { jobId }));
    load(bookId);
  } catch (e) {
    say(String(e), true);
    invoke("log_ui", { message: `Run now failed for job ${jobId}: ${e}` }).catch(() => {});
  }
}

/** Queue a job (or re-queue it) and start it now. */
async function queueAndRun(kind) {
  try {
    const job = await invoke("queue_job", { id: bookId, kind });
    await runJobNow(job.id);
  } catch (e) {
    say(String(e), true);
  }
}

function drawQuality() {
  const q = detail.quality;
  const box = $("quality");
  box.hidden = !q && !detail.files.includes("specs.json");
  if (box.hidden) return;
  const list = $("quality-list");
  list.textContent = "";
  $("previews").textContent = "";
  const actions = $("quality-actions");
  actions.textContent = "";
  const build = latest("build");
  const rebuild = el("button", q ? "" : "primary", q ? "Rebuild PDFs" : "Build PDFs");
  rebuild.title = "Makes interior.pdf, cover.pdf and the previews from specs.json, then runs the quality check (under a minute)";
  rebuild.disabled = build?.status === "running" || build?.status === "queued";
  rebuild.addEventListener("click", () => queueAndRun("build"));
  actions.appendChild(rebuild);
  if (!q) {
    $("quality-sum").textContent = "";
    $("quality-meta").textContent = "specs.json is ready. Build the PDFs to run the quality check.";
    return;
  }
  const checks = q.checks || [];
  const fails = checks.filter((c) => c.status === "fail").length;
  const warns = checks.filter((c) => c.status === "warn").length;
  $("quality-sum").textContent = fails ? `${fails} failed` : warns ? `passed · ${warns} to look at` : "passed";
  $("quality-sum").className = `count ${fails ? "bad" : "good"}`;
  $("quality-meta").textContent = [
    q.builtAt && `Built ${fmt(q.builtAt.replace("T", " "))}`,
    q.pages && `${q.pages} pages`,
    q.trim,
    q.spineIn != null && `spine ${q.spineIn} in`,
    q.coverIn && `cover ${q.coverIn[0]} x ${q.coverIn[1]} in`,
  ].filter(Boolean).join(" · ");

  const order = { fail: 0, warn: 1, pass: 2 };
  for (const c of [...checks].sort((x, y) => order[x.status] - order[y.status])) {
    const li = el("li", `chk ${c.status}`);
    li.appendChild(el("span", "mark", c.status === "pass" ? "✓" : c.status === "warn" ? "!" : "✕"));
    const body = el("div", "body");
    body.appendChild(el("div", "", c.label));
    if (c.status !== "pass" || c.id === "cover-size") body.appendChild(el("div", "sub", c.detail));
    if (c.id === "spelling" && Array.isArray(c.words)) {
      const words = el("div", "words");
      for (const w of c.words) {
        const b = el("button", "", `Add “${w}” to dictionary`);
        b.addEventListener("click", async () => {
          try {
            await invoke("add_dictionary_word", { word: w });
            b.disabled = true;
            b.textContent = `“${w}” added · rebuild to recheck`;
          } catch (e) {
            say(String(e), true);
          }
        });
        words.appendChild(b);
      }
      body.appendChild(words);
    }
    li.appendChild(body);
    list.appendChild(li);
  }

  // Previews: thumbnails, click to open full size.
  for (const name of detail.previews) {
    const key = `${bookId}/${name}/${q.builtAt}`;
    const fig = el("button", `thumb ${name === "cover.png" ? "wide" : ""}`);
    fig.title = `Open ${name} full size`;
    const img = el("img");
    img.alt = name;
    fig.appendChild(img);
    fig.addEventListener("click", () => invoke("open_preview", { id: bookId, name }).catch((e) => say(String(e), true)));
    $("previews").appendChild(fig);
    if (previewCache.has(key)) {
      img.src = previewCache.get(key);
    } else {
      invoke("preview_image", { id: bookId, name }).then((url) => {
        previewCache.set(key, url);
        img.src = url;
      }).catch(() => {});
    }
  }
}

function drawStepper() {
  const stepper = $("stepper");
  stepper.textContent = "";
  STEPS.forEach((st, i) => {
    const step = el("div", "step");
    let status = "Not started";
    {
      const j = latest(st.job);
      if (j) {
        status = { queued: "Queued", running: "Running", done: "Done", failed: "Failed", cancelled: "Cancelled" }[j.status];
        if (j.status === "done") step.classList.add("done");
        if (j.status === "running") step.classList.add("running");
        if (j.status === "failed") step.classList.add("failed");
      }
    }
    step.appendChild(el("div", "s", `${i + 1} · ${status}`));
    step.appendChild(el("div", "n", st.name));
    stepper.appendChild(step);
  });
}

function drawResearch() {
  const { book, research } = detail;
  $("score").textContent = book.nicheScore != null ? book.nicheScore.toFixed(1) : "–";
  const box = $("research");
  box.textContent = "";
  if (!research) {
    $("score-sub").textContent = "after research";
    const j = latest("research");
    box.appendChild(
      el("p", "later", j ? `Research job: ${j.status}. Results appear here when it's done.` : "Research hasn't been queued yet.")
    );
    $("decide").hidden = true;
    return;
  }
  $("score-sub").textContent = [research.demandLabel && `demand ${research.demandLabel}`, research.competitionLabel]
    .filter(Boolean)
    .join(" · ");
  const head = el("div");
  head.appendChild(el("span", `verdict ${book.verdict}`, book.verdict || "no verdict"));
  if (research.oneLine) head.appendChild(el("span", "", ` — ${research.oneLine}`));
  box.appendChild(head);
  kv(box, "Title", research.suggestedTitle);
  kv(box, "Subtitle", research.suggestedSubtitle);
  kv(box, "Buyer", research.targetBuyer);
  const price = research.priceUsd != null ? `$${Number(research.priceUsd).toFixed(2)}` : null;
  const range = Array.isArray(research.competitorPriceRange) && research.competitorPriceRange.every((x) => x != null)
    ? ` (others $${research.competitorPriceRange.map((x) => Number(x).toFixed(2)).join("–$")})`
    : "";
  kv(box, "Price", price && price + range);
  const fmtBits = [research.trim, research.pages && `${research.pages} pages`, research.ink && `${research.ink} ink`, research.paper && `${research.paper} paper`]
    .filter(Boolean)
    .join(" · ");
  kv(box, "Format", fmtBits);
  if (research.lowContent != null) kv(box, "Low-content", research.lowContent ? "yes" : "no");
  const rc = detail.reviewCheck;
  if (rc?.needed && !rc.notes && rc.done.length < rc.links.length) {
    box.appendChild(el("div", "research-nudge", "Amazon blocked this research. Check the reviews yourself (below) before you decide."));
  }
  $("decide").hidden = book.stage !== "researching" && book.stage !== "inbox";
}

function drawReviews() {
  const rc = detail.reviewCheck;
  const show = rc && (rc.needed || rc.notes || rc.done.length);
  $("reviews").hidden = !show;
  if (!show) return;
  const total = rc.links.length;
  $("reviews-count").textContent = total ? `${rc.done.length} of ${total}` : "";
  $("reviews-why").textContent = rc.needed
    ? "Amazon blocked the research job, so star ratings and real review complaints are missing. Spend about 15 minutes on these in your own browser (Amazon may ask you to sign in to see reviews). Tick each one off, then jot down what buyers complain about."
    : "Optional: read a few critical reviews yourself and note what buyers complain about.";
  const list = $("reviews-list");
  list.textContent = "";
  for (const link of rc.links) {
    const ticked = rc.done.includes(link.key);
    const li = el("li", ticked ? "ticked" : "");
    const label = el("label");
    const box = el("input");
    box.type = "checkbox";
    box.checked = ticked;
    box.addEventListener("change", () =>
      invoke("set_review_tick", { id: bookId, key: link.key, done: box.checked }).then(() => load(bookId)).catch((e) => say(String(e), true))
    );
    label.append(box, el("span", "", link.label));
    const open = el("button", "", "Open");
    open.title = link.url;
    open.addEventListener("click", () => invoke("open_review_link", { id: bookId, key: link.key }).catch((e) => say(String(e), true)));
    li.append(label, open);
    list.appendChild(li);
  }
  if (!total) list.appendChild(el("li", "later", "Research found no Amazon links to check."));
  // Don't overwrite what the person is typing.
  if ($("save-review-notes").hidden) $("review-notes").value = rc.notes;
}

function jobRow(j) {
  const li = el("li");
  const what = el("div", "what");
  const top = el("div");
  top.appendChild(el("span", "", `${JOB_NAMES[j.kind] || j.kind} · `));
  top.appendChild(el("span", `status ${j.status}`, j.status));
  what.appendChild(top);
  const bits = [`queued ${fmt(j.queuedAt)} (${j.trigger})`];
  if (j.startedAt) bits.push(`started ${fmt(j.startedAt)}`);
  if (j.durationMs != null && j.status !== "running") bits.push(minutes(j.durationMs));
  if (j.costUsd != null) bits.push(`≈ $${j.costUsd.toFixed(2)} of usage`);
  what.appendChild(el("div", "sub", bits.join(" · ")));
  if (j.error) what.appendChild(el("div", "err", j.error));
  if (j.warnings) what.appendChild(el("div", "warn", j.warnings));
  li.appendChild(what);

  const btns = el("div", "btns");
  if (j.status !== "running") {
    const run = el("button", "", j.status === "queued" ? "Run now" : "Run again");
    run.addEventListener("click", () => runJobNow(j.id));
    btns.appendChild(run);
  }
  if (j.status === "queued" || j.status === "running") {
    const cancel = el("button", "danger", "Cancel");
    cancel.addEventListener("click", () => invoke("cancel_job", { jobId: j.id }).then(() => load(bookId)).catch((e) => say(String(e), true)));
    btns.appendChild(cancel);
  }
  if (j.logFile) {
    const log = el("button", "", "Log");
    log.title = j.logFile;
    log.addEventListener("click", () => invoke("open_job_log", { jobId: j.id }).catch((e) => say(String(e), true)));
    btns.appendChild(log);
  }
  li.appendChild(btns);
  return li;
}

function drawJobs() {
  const list = $("jobs");
  list.textContent = "";
  // Newest of each kind first, then older runs (max 6 rows).
  detail.jobs.slice(0, 6).forEach((j) => list.appendChild(jobRow(j)));
  if (!detail.jobs.length) list.appendChild(el("li", "later", "No jobs yet."));

  const q = $("queue-buttons");
  q.textContent = "";
  for (const kind of ["research", "specs", "listing"]) {
    if (latest(kind)) continue;
    const b = el("button", "", `Queue ${JOB_NAMES[kind].toLowerCase()}`);
    b.addEventListener("click", () => invoke("queue_job", { id: bookId, kind }).then(() => load(bookId)).catch((e) => say(String(e), true)));
    q.appendChild(b);
  }
}

function drawFiles() {
  const box = $("files");
  box.textContent = "";
  for (const name of detail.files.filter((f) => f !== "idea.md")) {
    const b = el("button", "", `Open ${name}`);
    b.addEventListener("click", () => invoke("open_book_file", { id: bookId, name }).catch((e) => say(String(e), true)));
    box.appendChild(b);
  }
  const hasListing = detail.files.includes("listing.md");
  $("copy-listing").disabled = !hasListing;
  $("copy-listing").title = hasListing ? "Copies listing.md, ready to paste field by field into KDP" : "Run the Listing job first";
}

function draw() {
  const { book, events, stages, folder } = detail;
  const label = (k) => stages.find((s) => s.key === k)?.label || k;

  $("crumb-stage").textContent = label(book.stage);
  $("crumb-title").textContent = book.title;
  document.title = `${book.title} · ShelfHelper`;
  // Don't overwrite what the person is typing.
  if ($("save").hidden) {
    $("title").value = book.title;
    $("notes").value = book.notes;
  }

  drawStepper();
  drawResearch();
  drawReviews();
  drawQuality();
  drawSales();
  drawMails();
  drawFill();
  drawJobs();
  drawFiles();

  const sel = $("stage");
  sel.textContent = "";
  for (const st of stages) {
    const opt = el("option", "", st.label);
    opt.value = st.key;
    opt.selected = st.key === book.stage;
    sel.appendChild(opt);
  }
  $("since").textContent = fmt(book.stageChangedAt);
  $("added").textContent = `${fmt(book.createdAt)} · ${book.source}`;
  $("folder").textContent = `books\\${book.slug}`;
  $("folder").title = folder;

  const hist = $("history");
  hist.textContent = "";
  for (const ev of events) {
    const li = el("li");
    li.append(el("span", "at", fmt(ev.at)), el("span", "", ev.detail));
    hist.appendChild(li);
  }

  $("uploaded").disabled = book.stage !== "ready";
  $("uploaded").title =
    book.stage === "ready"
      ? "Use after you've uploaded this book to KDP yourself"
      : "Available once the book is in Ready to upload";
  $("park").textContent = book.stage === "parked" ? "Unpark (back to Inbox)" : "Park";
}

// ---------- Fill KDP ----------

const fillCopied = new Map(); // bookId -> Set of copied labels (this session only)
let fillFor = null;

async function drawFill() {
  const box = $("fill");
  const show = detail.files.includes("listing.md") && ["ready", "in_review", "needs_action"].includes(detail.book.stage);
  box.hidden = !show;
  if (!show) return;
  const id = bookId;
  let f;
  try {
    f = await invoke("kdp_fill", { id });
  } catch (e) {
    $("fill-missing").textContent = String(e);
    return;
  }
  if (id !== bookId) return; // another book was opened meanwhile
  const key = `${id}:${JSON.stringify(f)}`;
  if (fillFor === key) return; // unchanged: keep scroll position and ticks as they are
  fillFor = key;
  if (!fillCopied.has(id)) fillCopied.set(id, new Set());
  const copied = fillCopied.get(id);
  $("fill-missing").textContent = f.missing.length ? `Not ready yet: missing ${f.missing.join(", ")}.` : "";
  const wrap = $("fill-sections");
  wrap.textContent = "";
  let copyable = 0;
  for (const sec of f.sections) {
    wrap.appendChild(el("div", "fill-head", sec.title));
    for (const fld of sec.fields) {
      const row = el("div", "fill-row" + (fld.yours ? " yours" : ""));
      const left = el("div", "fill-left");
      left.appendChild(el("div", "fill-label", fld.label));
      const shown = fld.value.length > 160 ? fld.value.slice(0, 160).replace(/\s+/g, " ") + "…" : fld.value;
      left.appendChild(el("div", "fill-value", shown || "–"));
      if (fld.note) left.appendChild(el("div", "hint", fld.note));
      row.appendChild(left);
      if (fld.copy && fld.value) {
        copyable++;
        const btn = el("button", copied.has(fld.label) ? "done" : "", copied.has(fld.label) ? "Copied ✓" : "Copy");
        btn.addEventListener("click", async () => {
          try {
            await navigator.clipboard.writeText(fld.value);
            copied.add(fld.label);
            btn.textContent = "Copied ✓";
            btn.className = "done";
            $("fill-sum").textContent = `${copied.size} of ${copyable} copied`;
          } catch (e) {
            say(`Couldn't copy: ${e}`, true);
          }
        });
        row.appendChild(btn);
      } else if (fld.yours) {
        row.appendChild(el("span", "yours-tag", "yours"));
      }
      wrap.appendChild(row);
    }
  }
  $("fill-sum").textContent = `${copied.size} of ${copyable} copied`;
}

function drawSales() {
  const months = detail.salesMonths;
  $("sales").hidden = !months.length;
  if (!months.length) return;
  const body = $("sales-rows");
  body.textContent = "";
  let total = 0;
  for (const m of months) {
    total += m.units;
    const tr = el("tr");
    const label = new Date(`${m.month}-01T00:00`).toLocaleDateString(undefined, { month: "short", year: "numeric" });
    tr.append(el("td", "", label), el("td", "num", String(Math.round(m.units * 100) / 100)), el("td", "num", m.royalty.join(" + ") || "–"));
    body.appendChild(tr);
  }
  $("sales-sum").textContent = `${Math.round(total * 100) / 100} sold`;
}

function drawMails() {
  const mails = detail.mails;
  $("mails").hidden = !mails.length;
  const list = $("mail-list");
  list.textContent = "";
  for (const m of mails) {
    const li = el("li");
    li.append(el("span", "at", fmt(m.receivedAt)), el("span", m.kind === "action" ? "error" : "", m.subject));
    list.appendChild(li);
  }
}

async function markUploaded(force) {
  try {
    const warning = await invoke("mark_uploaded", { id: bookId, force });
    if (warning) {
      say(warning, true);
      const btn = el("button", "danger", "Mark as uploaded anyway");
      btn.addEventListener("click", () => markUploaded(true));
      $("msg-actions").appendChild(btn);
      $("msg-actions").hidden = false;
      return;
    }
    say("Marked as uploaded: counted toward this week's KDP limit. The Gmail watcher moves it to Live when KDP emails.");
  } catch (e) {
    say(String(e), true);
  }
}

let lastSig = "";

async function load(id) {
  if (id == null) return;
  if (id !== bookId) {
    $("save").hidden = true; // switching books discards unsaved typing
    $("save-review-notes").hidden = true;
    disarmDelete();
    say("");
  }
  bookId = id;
  try {
    const next = await invoke("get_book_detail", { id });
    // Redraw only when something changed. Rebuilding the buttons under the
    // mouse every 5 seconds could swallow a click (a "Run now" that did nothing).
    const sig = JSON.stringify(next) + Math.floor(Date.now() / 60000); // "5 min ago" texts still tick
    if (sig === lastSig) return;
    lastSig = sig;
    detail = next;
    draw();
  } catch (e) {
    say(String(e), true);
  }
}

async function move(stage) {
  try {
    await invoke("set_stage", { id: bookId, stage });
  } catch (e) {
    say(String(e), true);
  }
}

function disarmDelete() {
  clearTimeout(deleteArmed);
  deleteArmed = null;
  $("delete").textContent = "Delete";
}

// ---------- events ----------

$("close").addEventListener("click", () => getCurrentWindow().close());

for (const id of ["title", "notes"]) {
  $(id).addEventListener("input", () => ($("save").hidden = false));
}
$("save").addEventListener("click", async () => {
  try {
    await invoke("update_book", { id: bookId, title: $("title").value, notes: $("notes").value });
    $("save").hidden = true;
    say("Saved.");
    load(bookId);
  } catch (e) {
    say(String(e), true);
  }
});

$("review-notes").addEventListener("input", () => ($("save-review-notes").hidden = false));
$("save-review-notes").addEventListener("click", async () => {
  try {
    await invoke("save_review_notes", { id: bookId, notes: $("review-notes").value });
    $("save-review-notes").hidden = true;
    say("Notes saved to review-notes.md. The Listing job will use them.");
    load(bookId);
  } catch (e) {
    say(String(e), true);
  }
});

$("stage").addEventListener("change", (e) => move(e.target.value));
$("uploaded").addEventListener("click", () => markUploaded(false));
$("park").addEventListener("click", () => move(detail.book.stage === "parked" ? "inbox" : "parked"));
$("go").addEventListener("click", () => {
  say("Moving to Building…");
  invoke("research_decision", { id: bookId, go: true })
    .then(() => say("Moved to Building; Outline & specs queued. Click Run now on it, or it runs at the nightly time."))
    .catch((e) => say(`Go didn't work: ${e}`, true));
});
$("skip").addEventListener("click", () => invoke("research_decision", { id: bookId, go: false }).catch((e) => say(String(e), true)));
$("open-folder").addEventListener("click", () => invoke("open_book_folder", { id: bookId }).catch((e) => say(String(e), true)));
$("folder").addEventListener("click", () => invoke("open_book_folder", { id: bookId }).catch((e) => say(String(e), true)));

$("copy-listing").addEventListener("click", async () => {
  try {
    const text = await invoke("read_listing", { id: bookId });
    await navigator.clipboard.writeText(text);
    say("Listing copied. Paste it into a note, then copy each field into KDP.");
  } catch (e) {
    say(`Couldn't copy: ${e}`, true);
  }
});

$("delete").addEventListener("click", async () => {
  if (!deleteArmed) {
    $("delete").textContent = "Click again to delete";
    deleteArmed = setTimeout(disarmDelete, 4000);
    return;
  }
  disarmDelete();
  try {
    // Removes it from ShelfHelper; the build folder stays on disk. This window closes.
    await invoke("delete_book", { id: bookId });
  } catch (e) {
    say(String(e), true);
  }
});

listen("show-book", (e) => load(e.payload));
listen("books-changed", () => load(bookId));
// Jobs run in a separate process: refresh while one of this book's jobs is busy.
setInterval(() => {
  if (detail?.jobs.some((j) => j.status === "running" || j.status === "queued")) load(bookId);
}, 5_000);
invoke("detail_book_id").then(load);

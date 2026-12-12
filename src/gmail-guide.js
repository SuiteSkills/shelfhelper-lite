// The Gmail setup guide window. Text goes in with textContent only.

const { invoke } = window.__TAURI__.core;
const { getCurrentWindow } = window.__TAURI__.window;

const $ = (id) => document.getElementById(id);

window.addEventListener("error", (e) => invoke("log_ui", { message: `gmail-guide: ${e.message}` }).catch(() => {}));
window.addEventListener("unhandledrejection", (e) => invoke("log_ui", { message: `gmail-guide: ${e.reason}` }).catch(() => {}));

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function result(id, text, ok) {
  const box = $(id);
  box.textContent = text;
  box.className = `check-result ${ok ? "ok" : "bad"}`;
}

let busy = false;

async function refresh() {
  let o;
  try {
    o = await invoke("get_overview");
  } catch (e) {
    $("msg").textContent = String(e);
    return;
  }
  const g = o.gmail;
  const lite = o.edition === "lite";
  $("lite-note").hidden = !lite;
  $("choose").disabled = lite || busy;
  $("connect").disabled = lite || busy || !g.hasClient;
  $("watch").textContent = g.watch ? `(${g.watch})` : "";

  const list = $("status");
  list.textContent = "";
  const row = (ok, text) => {
    const li = el("li", ok ? "ok" : "todo");
    li.appendChild(el("span", "mark", ok ? "✓" : "○"));
    li.appendChild(el("span", "", text));
    list.appendChild(li);
  };
  row(g.hasClient, g.hasClient ? "Client file saved (steps 1–5 done)." : "Client file not saved yet (steps 1–5).");
  row(!!g.email, g.email ? `Connected as ${g.email}.` : "Not connected yet (step 6).");
  if (g.email && g.lastCheck) row(!g.error, g.error ? `Last check failed: ${g.error}` : `Last check ${g.lastCheck}: ${g.lastResult}`);
}

for (const b of document.querySelectorAll("[data-open]")) {
  b.addEventListener("click", () => invoke("open_gmail_setup", { what: b.dataset.open }).catch((e) => ($("msg").textContent = String(e))));
}

$("choose").addEventListener("click", async () => {
  try {
    const id = await invoke("gmail_choose_client");
    if (id) result("choose-result", `Saved. Client ${id}… is a Desktop app client. Go on to step 6.`, true);
  } catch (e) {
    result("choose-result", String(e), false);
  }
  refresh();
});

$("connect").addEventListener("click", async () => {
  busy = true;
  refresh();
  result("connect-result", "A Google page opened in your browser. Finish signing in there (up to 5 minutes)…", true);
  try {
    const email = await invoke("gmail_connect");
    result("connect-result", `Connected as ${email} (read-only). ShelfHelper is checking for KDP emails now.`, true);
  } catch (e) {
    result("connect-result", String(e).replace(/^NO_CLIENT: /, "Do step 5 first: "), false);
  }
  busy = false;
  refresh();
});

const close = () => getCurrentWindow().close();
$("close").addEventListener("click", close);
$("done").addEventListener("click", close);

refresh();
setInterval(refresh, 5000);

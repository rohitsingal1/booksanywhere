import RFB from "/novnc/core/rfb.js";
import keysyms from "/novnc/core/input/keysymdef.js";

const $ = (id) => document.getElementById(id);
const touch = matchMedia("(pointer: coarse)").matches;
let rfb = null, wanted = false, retry = 0, timer = 0, poll = 0;

// ---- Server calls ----

async function api(path, options = {}) {
  if (options.json) {
    options.body = JSON.stringify(options.json);
    options.headers = { "Content-Type": "application/json" };
  }
  let response;
  try { response = await fetch("/api/" + path, options); }
  catch { throw new Error("Can't reach the server. Check your connection."); }
  const text = await response.text();
  let data;
  try { data = JSON.parse(text); } catch { data = { error: text.slice(0, 200) }; }
  if (!response.ok) {
    if (response.status === 401 && path !== "login") showLogin();
    throw Object.assign(new Error(data.error || "Something went wrong."), { data, status: response.status });
  }
  return data;
}

function show(id) {
  for (const page of ["login", "lobby", "desk"]) $(page).hidden = page !== id;
}

// ---- Sign in ----

function showLogin() {
  disconnect();
  clearTimeout(poll);
  document.querySelectorAll("dialog[open]").forEach((dialog) => dialog.close());
  show("login");
}

$("login-form").onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target, button = form.querySelector("button");
  $("login-error").textContent = "";
  button.disabled = true;
  try {
    await api("login", { method: "POST", json: Object.fromEntries(new FormData(form)) });
    form.reset();
    $("code-row").hidden = true;
    await showLobby();
  } catch (error) {
    $("login-error").textContent = error.message;
    if (error.data?.code) { $("code-row").hidden = false; form.code.value = ""; form.code.focus(); }
  }
  button.disabled = false;
};

$("logout").onclick = async () => { await api("logout", { method: "POST" }).catch(() => {}); showLogin(); };

// ---- Lobby ----

async function showLobby() {
  clearTimeout(poll);
  const state = await api("state");
  if (!$("desk").hidden && wanted) return;
  show("lobby");
  $("hello").textContent = `Hello, ${state.user}`;
  $("lobby-error").textContent = state.problem || state.note;
  $("status").textContent =
    state.problem ? "" :
    !state.ready ? "Getting things ready for the first time. This takes a minute or two." :
    state.running ? "Tally is running, just as you left it." :
    state.installed ? `${state.used} of ${state.limit} session(s) in use.` :
    !state.admin ? "Tally isn't installed yet. Ask your admin." :
    state.installer ? "Tally isn't installed yet. Run the installer to begin." :
    "Tally isn't installed yet. Put Tally's setup .exe in the installer folder, then come back here.";
  $("open").textContent = state.running ? "Continue" : "Open Tally";
  $("open").disabled = !state.ready || !(state.running || state.installed);
  const versions = state.versions || [], list = JSON.stringify(versions);
  $("version-row").hidden = state.running || versions.length < 2;
  if ($("version").dataset.list !== list) {
    const before = $("version").value || localStorage.getItem("version");
    $("version").replaceChildren(...versions.map((path) => new Option(path.replace(/^C:\\|\\tally\.exe$/gi, ""), path)));
    if (versions.includes(before)) $("version").value = before;
    $("version").dataset.list = list;
  }
  $("size-row").hidden = state.running || !state.installed;
  $("install").hidden = !(state.admin && state.ready && state.installer && !state.running);
  $("admin").hidden = !state.sessions?.length;
  $("sessions").replaceChildren(...(state.sessions || []).map((session) => {
    const row = document.createElement("li"), name = document.createElement("span"), end = document.createElement("button");
    name.textContent = `${session.user}, since ${new Date(session.started * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`
      + (session.viewers ? "" : " (nobody watching)");
    end.textContent = "Force close"; end.className = "danger quiet";
    end.onclick = () => forceClose(session.user);
    row.append(name, end);
    return row;
  }));
  poll = setTimeout(() => { if (!$("lobby").hidden) showLobby().catch(() => { poll = setTimeout(showLobby, 5000); }); }, 5000);
}

function chosenSize() {
  if ($("size").value !== "auto") return $("size").value.split("x").map(Number);
  if (touch) {
    // Small enough to read on a phone, and shaped like the phone held sideways.
    const long = Math.max(screen.width, screen.height), short = Math.min(screen.width, screen.height);
    return [Math.max(1024, Math.min(1400, 640 * long / Math.max(short - 100, 1))), 640];
  }
  return [innerWidth, innerHeight - 52];
}

async function open(install) {
  const [width, height] = chosenSize();
  $("lobby-error").textContent = "";
  $("open").disabled = $("install").disabled = true;
  try {
    await api("session", { method: "POST", json: { width, height, install, version: install ? "" : $("version").value } });
    wanted = true; retry = 0;
    show("desk");
    connect();
  } catch (error) { $("lobby-error").textContent = error.message; }
  $("open").disabled = $("install").disabled = false;
}
$("open").onclick = () => open(false);
$("version").onchange = () => localStorage.setItem("version", $("version").value);
$("install").onclick = () => open(true);

async function forceClose(user) {
  $("confirm").returnValue = "";
  $("confirm").showModal();
  await new Promise((done) => $("confirm").addEventListener("close", done, { once: true }));
  if ($("confirm").returnValue !== "yes") return;
  await api("session?user=" + encodeURIComponent(user), { method: "DELETE" }).catch(() => {});
  leave();
}

// ---- The Tally screen ----

function connect() {
  clearTimeout(timer);
  $("link").textContent = "Connecting…";
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  const screen = new RFB($("screen"), `${scheme}://${location.host}/api/screen`, { wsProtocols: ["binary"] });
  rfb = screen;
  screen.background = "#101615";
  screen.qualityLevel = 7;
  screen.compressionLevel = 4;
  applyZoom();
  screen.addEventListener("connect", () => { retry = 0; $("link").textContent = ""; if (!touch) screen.focus(); });
  screen.addEventListener("clipboard", (event) => navigator.clipboard?.writeText(event.detail.text).catch(() => {}));
  screen.addEventListener("disconnect", async () => {
    if (rfb !== screen) return;
    rfb = null;
    if (!wanted) return;
    // Tally was closed, or the network dropped? Only the server knows.
    try {
      const state = await api("state");
      if (!state.running) return leave();
    } catch (error) { if (error.status === 401) return; }
    if (!wanted) return;
    $("link").textContent = "Connection lost. Trying again…";
    timer = setTimeout(connect, Math.min(1000 * 2 ** retry++, 10000));
  });
}

function disconnect() {
  wanted = false;
  clearTimeout(timer);
  const screen = rfb;
  rfb = null;
  screen?.disconnect();
}

function leave() {
  disconnect();
  if (document.fullscreenElement) document.exitFullscreen();
  showLobby().catch((error) => { if (error.status !== 401) { show("lobby"); $("lobby-error").textContent = error.message; } });
}
$("back").onclick = leave;
$("close").onclick = async () => { const state = await api("state").catch(() => null); if (state) forceClose(state.user); };

function applyZoom() {
  if (!rfb) return;
  const actual = $("zoom").getAttribute("aria-pressed") === "true";
  rfb.scaleViewport = !actual;
  rfb.clipViewport = actual;
  rfb.dragViewport = actual && touch;
}
const toggle = (button) => button.setAttribute("aria-pressed", button.getAttribute("aria-pressed") !== "true");
// A clicked button keeps the keyboard until Tally gets it back.
const resume = () => { if (!touch) rfb?.focus(); };
$("zoom").onclick = () => { toggle($("zoom")); applyZoom(); resume(); };

$("full").onclick = async () => {
  if (document.fullscreenElement) return document.exitFullscreen();
  // The whole page, not just #desk: on PCs with a touchscreen noVNC draws the mouse pointer
  // in an element of its own at the end of <body>, which would otherwise be left out.
  await document.documentElement.requestFullscreen?.();
  // Chrome and Edge can then also hand Esc, Ctrl+N, Ctrl+W and so on to Tally.
  await navigator.keyboard?.lock?.().catch(() => {});
  rfb?.focus();
};
document.addEventListener("fullscreenchange", () => {
  $("full").textContent = document.fullscreenElement ? "Exit full screen" : "Full screen";
  if (!document.fullscreenElement) navigator.keyboard?.unlock?.();
});

// ---- On-screen keys ----

const F = (n) => 0xffbd + n;
const MODS = { Ctrl: 0xffe3, Alt: 0xffe9, Shift: 0xffe1 };
const KEYS = [
  ["Esc", 0xff1b], ["Enter", 0xff0d], ["↑", 0xff52, "Up"], ["↓", 0xff54, "Down"], ["←", 0xff51, "Left"], ["→", 0xff53, "Right"],
  ["⌫", 0xff08, "Backspace"], ["Tab", 0xff09], ["Space", 0x20], ["PgUp", 0xff55], ["PgDn", 0xff56],
  ...Object.keys(MODS).map((name) => [name]),
  ...Array.from({ length: 12 }, (_, i) => ["F" + (i + 1), F(i + 1)]),
  ["Go To", "g", "Alt+G", "Alt"], ["Accept", "a", "Ctrl+A", "Ctrl"], ["Create", "c", "Alt+C", "Alt"],
  ["Export", "e", "Alt+E", "Alt"], ["Print", "p", "Alt+P", "Alt"],
];

function send(keysym, extra = []) {
  if (!rfb) return;
  const held = [...$("keys").querySelectorAll("[data-mod][aria-pressed=true]")];
  const mods = [...new Set([...held.map((button) => button.dataset.mod), ...extra])];
  mods.forEach((mod) => rfb.sendKey(MODS[mod], null, true));
  rfb.sendKey(keysym, null);
  mods.reverse().forEach((mod) => rfb.sendKey(MODS[mod], null, false));
  held.forEach((button) => button.setAttribute("aria-pressed", "false"));
}

for (const [label, key, title, mod] of KEYS) {
  const button = document.createElement("button");
  button.textContent = label;
  if (title) { button.title = title; button.setAttribute("aria-label", `${label} (${title})`); }
  if (MODS[label]) { button.dataset.mod = label; button.setAttribute("aria-pressed", "false"); }
  // Keep focus where it is, so tapping a key doesn't close the phone's keyboard.
  button.onpointerdown = (event) => event.preventDefault();
  button.onclick = () => MODS[label] ? toggle(button) : send(typeof key === "string" ? key.charCodeAt(0) : key, mod ? [mod] : []);
  $("keys").append(button);
}
$("keys-toggle").onclick = () => { toggle($("keys-toggle")); $("keys").hidden = !$("keys").hidden; resume(); };
if (touch) $("keys-toggle").click();

// ---- Phone keyboard ----
// Phone keyboards don't send real key presses, so we watch what changes in a hidden
// box. It always holds some filler, so that Backspace has something to delete.

const box = $("hidden-input"), FILLER = "_".repeat(50);
let before = FILLER;
const refill = () => { box.value = before = FILLER; box.setSelectionRange(FILLER.length, FILLER.length); };
$("keyboard").onpointerdown = (event) => event.preventDefault();
$("keyboard").onclick = () => { if (document.activeElement === box) box.blur(); else { refill(); box.focus(); } };
box.addEventListener("input", (event) => {
  const now = box.value;
  let same = 0;
  while (same < before.length && same < now.length && before[same] === now[same]) same++;
  for (let i = same; i < before.length; i++) send(0xff08);
  type(now.slice(same));
  before = now;
  if (!event.isComposing && (now.length > 150 || now.length < 10)) refill();
});
box.addEventListener("compositionend", () => { if (box.value.length > 150) refill(); });
box.addEventListener("keydown", (event) => {
  const named = { Escape: 0xff1b, Tab: 0xff09, ArrowUp: 0xff52, ArrowDown: 0xff54, ArrowLeft: 0xff51, ArrowRight: 0xff53 }[event.key];
  if (named) { event.preventDefault(); send(named); }
});

function type(text) {
  for (const letter of text) send(letter === "\n" ? 0xff0d : letter === "\t" ? 0xff09 : keysyms.lookup(letter.codePointAt(0)));
}

$("type-text").onclick = () => { $("typing-text").value = ""; $("typing").returnValue = ""; $("typing").showModal(); };
$("typing").addEventListener("close", async () => {
  if ($("typing").returnValue !== "yes") return;
  for (const letter of $("typing-text").value.replace(/\r/g, "").replace(/\n+$/, "")) {
    type(letter);
    await new Promise((done) => setTimeout(done, 12));
  }
  rfb?.focus();
});

// ---- Files ----

async function listFiles() {
  const files = await api("files");
  $("file-list").replaceChildren(...files.map((file) => {
    const row = document.createElement("li"), link = document.createElement("a"), info = document.createElement("small"), bin = document.createElement("button");
    link.textContent = file.name;
    link.href = "/api/files/" + encodeURIComponent(file.name);
    link.download = file.name;
    info.textContent = file.size < 1e6 ? `${Math.ceil(file.size / 1000)} KB` : `${(file.size / 1e6).toFixed(1)} MB`;
    bin.textContent = "Delete"; bin.className = "quiet danger";
    bin.onclick = async () => {
      if (bin.dataset.sure) { await api("files/" + encodeURIComponent(file.name), { method: "DELETE" }).catch(fileError); return listFiles(); }
      bin.dataset.sure = 1; bin.textContent = "Really delete?";
    };
    row.append(link, info, bin);
    return row;
  }));
  if (!files.length) { const row = document.createElement("li"); row.textContent = "Nothing here yet."; $("file-list").append(row); }
}
const fileError = (error) => { $("files-error").textContent = error.message; };
const showFiles = () => { $("files-error").textContent = ""; $("files").showModal(); listFiles().catch(fileError); };
$("show-files").onclick = $("files-top").onclick = showFiles;
$("files-close").onclick = () => $("files").close();
$("files").addEventListener("close", resume);
$("upload").onchange = async (event) => {
  const [file] = event.target.files;
  if (!file) return;
  const form = new FormData();
  form.append("file", file);
  $("files-error").textContent = "";
  await api("files", { method: "POST", body: form }).catch(fileError);
  event.target.value = "";
  listFiles().catch(fileError);
};

showLobby().catch((error) => { if (error.status !== 401) { show("lobby"); $("lobby-error").textContent = error.message; } });

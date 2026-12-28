const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const fields = ["data_dir", "exports_dir", "installer_dir", "max_sessions", "port", "tunnel_token"];
const folders = ["data_dir", "exports_dir", "installer_dir"];
const tabs = ["home", "people", "folders", "outside", "settings", "about"];
const gb = (bytes) => (bytes / 1e9).toFixed(1) + " GB";

// The app runs on Windows and Linux. Texts for only one of them are marked with data-on.
const linux = navigator.userAgent.includes("Linux");
document.querySelectorAll("[data-on]").forEach((part) => (part.hidden = (part.dataset.on === "linux") !== linux));

// Everything the page shows comes from here; render() draws it.
let phase = "";          // "setup", "restart", "old" or "ready"
let server = "stopped";  // "stopped", "starting" or "running"
let users = null;        // null until they have been read
let link = { on: false, url: "", connected: false, error: "" };  // access from anywhere
let picked = "";         // Tally setup file chosen in this window
let applied = "";        // the settings the running server was started with
let gate = { locked: true, name: "", has_admin: false };  // the app itself refuses too, see guard() in main.rs
const forAdmins = ["people", "folders", "outside", "settings"];
let tab = "home", busy = false, editing = null;

function settings() {
  const s = Object.fromEntries(fields.map((f) => [f, $(f).value.trim()]));
  s.max_sessions = Number(s.max_sessions) || 0;
  s.port = Number(s.port) || 0;
  return s;
}

function say(message) {
  $("message").hidden = !message;
  $("log").textContent = message || "";
}
$("message-close").onclick = () => say("");

function render() {
  const ready = phase === "ready", up = ready && server === "running";
  const locked = gate.locked && gate.has_admin && (ready || phase === "old");
  const admin = locked || Boolean(users?.some((user) => user.admin));
  if (locked && forAdmins.includes(tab)) tab = "home";
  for (const id of ["setup", "restart", "old"]) $(id).hidden = phase !== id;
  $("tabs").hidden = !ready;
  for (const id of tabs) {
    $(id).hidden = !ready || tab !== id;
    $("tab-" + id).setAttribute("aria-selected", tab === id);
    $("tab-" + id).hidden = locked && forAdmins.includes(id);
  }
  $("locked").hidden = $("unlock").hidden = !locked;
  $("lock").hidden = locked || !gate.name;
  $("lock").title = `Unlocked by ${gate.name}`;
  $("lock").disabled = $("unlock").disabled = busy;
  $("step-admin").hidden = $("step-tally").hidden = locked;
  $("main").inert = busy;
  $("start").hidden = !ready || server !== "stopped";
  $("stop").hidden = !ready || server === "stopped";
  $("browser").hidden = !up;
  $("start").disabled = $("stop").disabled = busy;
  $("dot").className = up ? "on" : "";
  if (!busy) {
    $("status").textContent = {
      setup: "Not set up yet", restart: "Waiting for a restart", old: "Needs replacing",
      ready: { running: "Running", starting: "Starting the server…", stopped: "Stopped" }[server],
    }[phase] || "Checking…";
  }

  // The browser is no use before someone can sign in and install Tally.
  const reason = users && !admin ? "Add an admin user first. Then you can open the browser."
    : !up ? "Press Start at the top to open Tally in the browser." : "";
  for (const id of ["browser", "open-tally", "run-setup"]) {
    $(id).disabled = busy || !up || !admin;
    $(id).title = reason;
  }
  $("why").textContent = reason;
  $("why").hidden = !reason;
  const names = (users || []).filter((user) => user.admin).map((user) => user.name).join(", ");
  $("step-admin").className = admin ? "done" : "";
  $("admin-text").textContent = !users ? "Checking…" : admin ? `Admin: ${names}` : "Needed before anyone can sign in. Only an admin can install Tally.";
  $("go-people").textContent = admin ? "Manage users" : "Add admin";
  $("step-tally").className = picked ? "done" : "";
  $("picked").hidden = $("picked-next").hidden = $("run-setup").hidden = !picked;
  $("picked").textContent = `${picked} is ready to install.`;
  $("tally").textContent = picked ? "Choose another" : "Choose file";

  const s = settings(), address = `http://localhost:${s.port}`;
  for (const id of ["address", "port-address", "tunnel-address"]) $(id).textContent = address;
  for (const id of folders) $("show-" + id).textContent = s[id];
  $("changed").hidden = !ready || locked || server === "stopped" || !applied || JSON.stringify(s) === applied;
  renderUsers();

  const coded = (users || []).some((user) => user.two_factor);
  const missing = (users || []).filter((user) => !user.two_factor).map((user) => user.name).join(", ");
  $("share").checked = link.on;
  $("share").disabled = busy || !link.on && !(up && coded);
  const blocked = link.on ? "" : !up ? "Start the server first." : !coded ? "First turn on the authenticator code for yourself: Users, Edit." : "";
  $("share-why").hidden = !blocked;
  $("share-why").textContent = blocked;
  $("link").hidden = !link.on;
  const live = link.connected && Boolean(link.url);
  $("link-text").textContent = link.error || (live ? "Open this address on any device:" : "Getting an address from Cloudflare. This takes about 20 seconds…");
  $("link-row").hidden = !live;
  $("link-url").textContent = link.url;
  $("without").textContent = missing ? `Not yet turned on for: ${missing}.` : "";
}

function renderUsers() {
  $("no-users").hidden = !users || users.length > 0;
  const admins = (users || []).filter((user) => user.admin).length;
  $("rows").replaceChildren(...(users || []).map((user) => {
    const row = document.createElement("tr"), last = user.admin && admins === 1;
    const cell = (...content) => { const td = document.createElement("td"); td.append(...content); row.append(td); };
    const role = document.createElement("span");
    role.className = user.admin ? "badge is-admin" : "badge";
    role.textContent = user.admin ? "Admin" : "Staff";
    const edit = document.createElement("button"), bin = document.createElement("button");
    edit.textContent = "Edit"; edit.className = "quiet";
    edit.setAttribute("aria-label", `Edit ${user.name}`);
    edit.onclick = () => userForm(user, last);
    bin.textContent = "Delete"; bin.className = "quiet";
    bin.setAttribute("aria-label", `Delete ${user.name}`);
    bin.disabled = last;
    if (last) bin.title = "The only admin can't be deleted. Make someone else an admin first.";
    bin.onclick = () => ask(`Delete ${user.name}?`, "They are signed out and can't sign in again. Tally data isn't touched.", "Delete user",
      () => work("Deleting user…", async () => { await invoke("remove_user", { name: user.name }); await readUsers(); }));
    cell(user.name); cell(role); cell(user.two_factor ? "Required" : "Not used"); cell(edit, bin);
    return row;
  }));
}

// ---- Progress: a percentage where there is a real one, otherwise a moving bar and the time ----

let began = 0, ticking = 0, part = null;
function tick() {
  const seconds = Math.floor((Date.now() - began) / 1000);
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  $("elapsed").textContent = part === null ? time : `${Math.round(part * 100)}%  ${time}`;
}
function progress(value) {
  part = value;
  if (value === null) $("bar").removeAttribute("value"); else $("bar").value = value;
  if (!ticking) { began = Date.now(); ticking = setInterval(tick, 1000); }
  $("progress").hidden = false;
  tick();
}
function progressDone() {
  clearInterval(ticking);
  ticking = 0;
  $("progress").hidden = true;
}
function stage(label) {
  progressDone();
  $("status").textContent = label;
  progress(null);
}

// ---- Reading the state ----

async function load() {
  const o = await invoke("overview");
  gate = await invoke("gate");
  phase = o.waiting_for_restart ? "restart" : !o.installed ? "setup" : o.outdated ? "old" : "ready";
  fields.forEach((f) => ($(f).value = o.settings[f]));
  applied = JSON.stringify(settings());
  $("autostart").checked = o.autostart;
  $("space").textContent = `Needs about ${gb(o.need_bytes)}, including Tally. This drive has ${gb(o.free_bytes)} free.`;
  render();
  if (phase === "ready") await readUsers();
}
async function readUsers() {
  users = gate.locked ? null : await invoke("users");
  render();
}
async function refresh() {
  if (busy || phase !== "ready") return;
  const now = await invoke("running", { port: JSON.parse(applied).port }).catch(() => "stopped");
  const lately = await invoke("link").catch(() => link);
  const lock = await invoke("gate").catch(() => gate);
  if (busy) return;
  if (lock.locked && !gate.locked) return lockedNow();
  gate = lock;
  server = now;
  link = lately;
  if (server !== "starting") progressDone(); else if (!ticking) progress(null);
  render();
}

// ---- The lock ----

// Forget what only an admin may see, also in fields and open dialogs.
async function lockedNow() {
  gate = { ...gate, locked: true, name: "" };
  users = null;
  picked = "";
  document.querySelectorAll("dialog[open]").forEach((dialog) => dialog.close());
  render();
  if (busy) stale = true; else await load().catch(problem);
}
let stale = false;  // locked during some work: read everything again after it
let next = null;  // what to do once an admin has signed in
function asAdmin(job = () => {}) {
  if (!gate.locked) return job();
  if ($("unlock-dialog").open) $("unlock-dialog").close();
  next = job;
  $("unlock-dialog").showModal();
  $("unlock-name").focus();
}
$("unlock-dialog").onclose = () => {
  $("unlock-form").reset();
  $("unlock-code-row").hidden = true;
  $("unlock-error").textContent = "";
  next = null;
};
$("unlock-form").onsubmit = async (event) => {
  event.preventDefault();
  const button = $("unlock-form").querySelector(".primary");
  if (button.disabled) return;
  button.disabled = true;
  $("unlock-error").textContent = "";
  try {
    const answer = await invoke("unlock", {
      name: $("unlock-name").value.trim().toLowerCase(), password: $("unlock-password").value,
      code: $("unlock-code").value.replace(/\s/g, ""),
    });
    if (answer === "code") {
      $("unlock-code-row").hidden = false;
      $("unlock-code").focus();
    } else {
      const job = next;
      $("unlock-dialog").close();
      say("");
      await load();
      job?.();
    }
  } catch (error) {
    $("unlock-error").textContent = String(error);
    ($("unlock-code-row").hidden ? $("unlock-password") : $("unlock-code")).select();
  }
  button.disabled = false;
};
$("unlock").onclick = $("unlock-home").onclick = () => asAdmin();
$("lock").onclick = () => invoke("lock").catch(problem);
let touched = 0;
for (const kind of ["pointerdown", "keydown", "wheel"]) {
  addEventListener(kind, () => {
    if (gate.locked || Date.now() - touched < 5000) return;
    touched = Date.now();
    invoke("touch").catch(() => {});
  }, { capture: true, passive: true });
}

function problem(error) {
  if (String(error) === "LOCKED") return lockedNow().then(() => asAdmin());
  if (String(error).includes("PORT_IN_USE")) return portForm();
  say(String(error));
}
async function work(label, job) {
  if (busy) return;
  busy = true;
  say("");
  render();
  stage(label);
  let failed = null;
  try { await job(); } catch (error) { failed = error; }
  busy = false;
  progressDone();
  if (stale) { stale = false; await load().catch(problem); }
  render();
  await refresh();
  if (failed !== null) problem(failed);
}

// ---- Setup and server ----

async function startServer() {
  stage("Starting the server…");
  const s = settings();
  await invoke("start", { settings: s });
  applied = JSON.stringify(s);
}
const install = (replace) => work("Setting up…", async () => {
  const s = settings();
  try {
    if (await invoke("setup", { settings: s, replace }) !== "ok") return;
  } finally { users = null; await load(); }
  await startServer();
});
$("install").onclick = $("retry").onclick = () => install(false);
$("replace").onclick = () => asAdmin(() => ask("Replace the server?", linux
  ? "Your Tally, its licence activation, the users and your folders are kept."
  : "The Tally inside it, its licence activation and the users are deleted. Your folders and the Tally on Windows are kept.", linux ? "Replace" : "Delete and replace", () => install(true)));
$("restart-now").onclick = () => invoke("restart_windows").catch(problem);
$("quit").onclick = () => invoke("quit_app").catch(problem);
$("start").onclick = () => work("Starting the server…", startServer);
const quitFirst = "Quit Tally in every browser first. Anything not yet saved in Tally will be lost.";
$("stop").onclick = () => asAdmin(() => ask("Stop the server?", quitFirst, "Stop", () => work("Stopping…", () => invoke("stop"))));
$("apply").onclick = () => ask("Restart the server?", quitFirst, "Restart", () => work("Stopping…", async () => {
  await invoke("stop");
  await startServer();
}));

async function portForm() {
  if (gate.locked) {
    say(`Port ${settings().port} is used by another program, so the server can't start. An admin can unlock this app and choose another port.`);
    return;
  }
  const old = settings().port, free = await invoke("free_port", { after: old }).catch(() => null);
  $("port-old").textContent = old;
  $("port-new").value = free || "";
  $("port-hint").textContent = (free ? `${free} is free. ` : "") + "Afterwards, use the new number in the address on every device. If you use Cloudflare, change it there too.";
  $("port-dialog").showModal();
}
$("port-form").onsubmit = (event) => {
  event.preventDefault();
  $("port").value = $("port-new").value;
  $("port-dialog").close();
  work("Starting the server…", startServer);
};

// ---- Home ----

const browse = (event) => { event?.preventDefault(); if (!$("browser").disabled) invoke("open_browser", { port: JSON.parse(applied).port }).catch(problem); };
for (const id of ["browser", "open-tally", "run-setup", "address"]) $(id).onclick = browse;
$("tally").onclick = async () => {
  try { picked = (await invoke("pick_tally", { folder: settings().installer_dir })) || picked; } catch (error) { problem(error); }
  render();
};
$("go-people").onclick = () => { openTab("people"); if (!users?.some((user) => user.admin)) userForm(null); };

// ---- Access from anywhere ----

$("share").onchange = () => {
  const on = $("share").checked;
  work(on ? "Turning on access from anywhere…" : "Turning off access from anywhere…", () => invoke("set_share", { on }));
};
$("link-copy").onclick = async () => {
  await navigator.clipboard.writeText(link.url).catch(problem);
  $("link-copy").textContent = "Copied";
  setTimeout(() => ($("link-copy").textContent = "Copy address"), 2000);
};

// ---- Help and about ----

document.querySelectorAll("[data-link]").forEach((button) => (button.onclick = () =>
  invoke("open_link", { name: button.dataset.link }).catch(problem)));
invoke("version").then((version) => ($("version").textContent = version)).catch(() => {});

// ---- Users ----

function userForm(user, last = false) {
  editing = user;
  const first = !users?.some((other) => other.admin);
  $("user-title").textContent = user ? `Edit ${user.name}` : first ? "Add the first admin" : "Add user";
  $("name").value = user?.name || "";
  $("name").readOnly = Boolean(user);
  $("password").value = "";
  $("password").required = !user;
  $("password-label").textContent = user ? "New password (leave empty to keep the present one)" : "Password (10 characters or more)";
  $("admin").checked = user ? user.admin : first;
  $("admin").disabled = first || last;
  $("admin-hint").textContent = first || last ? "At least one user must be an admin." : "Admins can install Tally and close other people's sessions.";
  $("two_factor").checked = Boolean(user?.two_factor);
  $("user-error").textContent = "";
  $("user-dialog").showModal();
}
// The key is saved only after a right code, so a failed scan can't lock anyone out.
let pending = null;
async function askForCode(name) {
  const made = await invoke("new_key", { name });
  pending = { name, key: made.key };
  $("code-title").textContent = `Authenticator code for ${name}`;
  $("code-key").textContent = made.key;
  $("code").value = "";
  $("code-error").textContent = "";
  const svg = new DOMParser().parseFromString(made.qr, "image/svg+xml").documentElement;
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "QR code for the authenticator app");
  $("code-qr").replaceChildren(svg);
  $("code-dialog").showModal();
  $("code").focus();
}
$("code-form").onsubmit = async (event) => {
  event.preventDefault();
  const now = pending;
  const button = $("code-form").querySelector(".primary");
  button.disabled = true;
  $("code-error").textContent = "";
  try {
    await invoke("confirm_key", { ...now, code: $("code").value.replace(/\s/g, "") });
    if (pending === now) { pending = null; $("code-dialog").close(); }
    await readUsers();
  } catch (error) { $("code-error").textContent = String(error); $("code").select(); }
  button.disabled = false;
};
$("code-dialog").onclose = () => {
  $("code-qr").replaceChildren();
  $("code-key").textContent = "";
  if (pending) say(`The authenticator code is not turned on for ${pending.name}. To try again, choose Edit under Users.`);
  pending = null;
};
$("new-user").onclick = () => userForm(null);
$("user").onsubmit = async (event) => {
  event.preventDefault();
  const name = $("name").value.trim().toLowerCase();
  if (!editing && users?.some((user) => user.name === name)) {
    $("user-error").textContent = `${name} already exists. Use Edit instead.`;
    return;
  }
  const save = event.submitter || $("user").querySelector(".primary");
  save.disabled = true;
  try {
    const wanted = $("two_factor").checked;
    const had = Boolean(users?.find((user) => user.name === name)?.two_factor);
    await invoke(editing ? "edit_user" : "add_user", {
      name, password: $("password").value, admin: $("admin").checked, twoFactor: $("two_factor").checked,
    });
    $("user-dialog").close();
    $("password").value = "";
    gate = await invoke("gate");
    await readUsers();
    say("");
    if (wanted && !had) await askForCode(name).catch(problem);
  } catch (error) { $("user-error").textContent = String(error); }
  save.disabled = false;
};

// ---- Folders, settings, tabs and dialogs ----

document.querySelectorAll("[data-pick]").forEach((button) => (button.onclick = async () => {
  const path = await invoke("pick_folder");
  if (path) { $(button.dataset.pick).value = path; render(); }
}));
document.querySelectorAll("[data-open]").forEach((button) => (button.onclick = () =>
  invoke("open_folder", { path: $(button.dataset.open).value }).catch(problem)));
for (const id of ["port", "max_sessions", "tunnel_token"]) $(id).oninput = render;
$("autostart").onchange = () => invoke("set_autostart", { on: $("autostart").checked }).catch(problem);

function openTab(id) { tab = id; render(); }
tabs.forEach((id) => {
  $("tab-" + id).onclick = () => openTab(id);
  $("tab-" + id).onkeydown = (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (step) {
      const shown = tabs.filter((name) => !$("tab-" + name).hidden);
      const other = shown[(shown.indexOf(id) + step + shown.length) % shown.length];
      openTab(other);
      $("tab-" + other).focus();
    }
  };
});
function ask(title, message, yes, job) {
  $("ask-title").textContent = title;
  $("ask-text").textContent = message;
  $("ask-yes").textContent = yes;
  $("ask-yes").onclick = () => { $("ask").close(); job(); };
  $("ask").showModal();
}
document.querySelectorAll("[data-close]").forEach((button) => (button.onclick = () => button.closest("dialog").close()));

listen("step", (event) => stage(event.payload));
listen("progress", (event) => { if (busy) progress(event.payload); });
listen("locked", lockedNow);
listen("unlock-to-quit", () => asAdmin(() => invoke("quit_app").catch(problem)));
listen("problem", (event) => problem(event.payload));
render();
load().catch(problem).finally(() => {
  if (phase === "restart") install(false); // back after the restart
  refresh();
  setInterval(refresh, 3000);
});

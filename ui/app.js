const by = (id) => document.getElementById(id),
  text = (id, s) => {
    const el = by(id);
    if (el.textContent !== s || el.childElementCount) el.textContent = s;
    return s;
  };
const send = (cmd, data = {}) => window.ipc.postMessage(JSON.stringify({ cmd, ...data }));
const pick = (kind) => send("pick", { kind });
const icons = {
  gear: "M9 4l1-2h4l1 2 2 1 2-.4 2 3.5-1.5 1.7v4.4L21 16l-2 3.4-2-.4-2 1-1 2h-4l-1-2-2-1-2 .4L3 16l1.5-1.8V10L3 8l2-3.4L7 5z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0",
  min: "M5 12h14",
  max: "M5 5h14v14H5z",
  x: "M5 5l14 14M19 5 5 19",
  copy: "M9 9h12v12H9z M15 6V3H3v12h3",
  move: "M3 12h18m-6-6 6 6-6 6M9 6l-6 6 6 6",
  files: "M7 3h8l5 5v11H7z M15 3v6h5M3 7v15h12",
  shield: "M12 2 4 5v6q0 7 8 11 8-4 8-11V5z M8.5 12l2.5 2.5 5-5",
  plus: "M12 4v16M4 12h16",
  folder: "M2 6q0-2 2-2h6l3 3h7q2 0 2 2v9q0 2-2 2H4q-2 0-2-2z M2 10h20",
  list: "M8 6h13M8 12h13M8 18h13M3 6h1M3 12h1M3 18h1",
  history: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3.5 2",
  right: "M3 12h17M14 5l7 7-7 7",
  pause: "M7 5v14M17 5v14",
  play: "M6 4v16l13-8z",
  stop: "M5 5h14v14H5z",
};
function icon(el, name) {
  const ns = "http://www.w3.org/2000/svg",
    svg = document.createElementNS(ns, "svg"),
    p = document.createElementNS(ns, "path");
  for (const [key, value] of Object.entries({
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "stroke-width": "1.75",
    class: "icon",
    "aria-hidden": "true",
  }))
    svg.setAttribute(key, value);
  p.setAttribute("d", icons[name]);
  svg.append(p);
  el.prepend(svg);
  if (el.title) el.setAttribute("aria-label", el.title);
}
document.querySelectorAll("[data-icon]").forEach((el) => icon(el, el.dataset.icon));
const bar = document.querySelector(".bar");
bar.onmousedown = (e) => {
  if (!e.target.closest("button") && e.button === 0) send("drag");
};
bar.ondblclick = (e) => {
  if (!e.target.closest("button")) send("max");
};
let sources = [],
  destination = "",
  mode = "copy",
  rechecking = false,
  running = false,
  finished = false,
  paused = false,
  stopping = false,
  pending,
  err,
  stats,
  timer,
  toastTimer;
let start, last, previous, history, rate, pausedAt;
// For the time left: how much was done when, without the time in which a drive didn't answer.
let course, moving, silent, filesBefore, filesRate;
const clean = (p) =>
  String(p || "")
    .replace(/^\\\\\?\\UNC\\/, "\\\\")
    .replace(/^\\\\\?\\/, "");
const leaf = (p) => clean(p).split(/[\\/]/).pop();
// What the engine calls the end of a file, in words. The saved report keeps the engine's own.
const status = (s) =>
  ({
    Failed: t("Failed"),
    Skipped: t("Skipped"),
    Verified: t("Verified"),
    Copied: t("Copied"),
    Moved: t("Moved"),
    Matched: t("Matched"),
    Hashed: t("Hashed"),
  })[s] || s;
function toast(s) {
  const el = by("toast");
  el.textContent = s;
  el.hidden = false;
  if (document.querySelector("dialog[open]")) document.querySelector("dialog[open]").append(el);
  else document.body.append(el);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (el.hidden = true), 4500);
}
function theme(t) {
  if (![...document.querySelectorAll("[data-theme]")].some((el) => el.dataset.theme === t)) t = "pine";
  document.body.className = t;
  document
    .querySelectorAll("[data-theme]")
    .forEach((el) => {
      const active = el.dataset.theme === t;
      el.classList.toggle("active", active);
      el.setAttribute("aria-pressed", active);
    });
}
by("gear").onclick = () => by("settings").showModal();
by("licencesOpen").onclick = () => send("licences");
by("updatesOpen").onclick = () => {
  by("updates").showModal();
  send("refreshUpdates");
};
by("updatesClose").onclick = () => by("updates").close();
by("checkNow").onclick = () => send("check");
by("previewReminder").onclick = () => send("previewReminder");
by("viewRelease").onclick = () => send("releases");
by("autoCheck").onchange = () => send("prefs", {automatic: by("autoCheck").checked});
by("remind").onchange = () => send("prefs", {reminders: by("remind").checked});
let shownUpdates;
function updateSettings(u) {
  shownUpdates = u;
  by("autoCheck").checked = u.automatic;
  by("remind").checked = u.reminders;
  by("autoCheck").disabled = by("remind").disabled = !!u.storageError;
  by("settingsWarning").hidden = !u.storageError;
  text("settingsWarning", u.storageError ? sentences(u.storageError, t("Automatic checks and reminders are paused.")) : "");
  by("checkNow").disabled = u.busy;
  text("installed", t("Hikyaku {version} · Installed", { version: u.version }));
  text("checkNow", u.busy ? t("Checking…") : t("Check now"));
  by("viewRelease").hidden = !u.newer;
  by("updatesOpen").classList.toggle("available", u.newer);
  text("updatesOpen", u.newer ? t("Update available") : t("Check for updates"));
  text("releaseStatus", u.busy ? t("Checking GitHub Releases…") :
    u.error || (u.stale ? t("Saved result expired. Check again for the latest version.") :
    u.newer ? t("Version {version} is available.", { version: u.latest }) :
    !u.checked ? t("Ready to check GitHub Releases.") :
    !u.latest ? t("No public stable release found.") : t("You’re up to date.")));
  const checked = new Date(u.checked * 1000);
  text("lastCheck", u.checked && Number.isFinite(checked.getTime()) ? t("Last successful check {when}", { when: moment(checked) }) : "");
}
function shellHelp() {
  text("shellHelp", by("shell").value === "auto"
    ? t("Copies and cuts start automatically. After a move, the originals go to the Recycle Bin. You choose what happens to existing files. Resets on exit.")
    : t("Applies to supported folders while Hikyaku is open or minimized. Resets on exit."));
}
by("shell").onchange = (e) => {
  const setting = e.target.value;
  shellHelp();
  send("shell", { on: setting !== "off", auto: setting === "auto" });
};
/** What pasting in Explorer does. Null: this Hikyaku isn't installed, and has only Ctrl + V while it is open. */
function inExplorer(now) {
  by("whenInstalled").hidden = !now;
  by("whenPortable").hidden = !!now;
  if (!now) return;
  by("inExplorer").value = now.way;
  by("inMenu").checked = now.menu;
}
by("inExplorer").onchange = by("inMenu").onchange = () =>
  send("explorer in", { way: by("inExplorer").value, menu: by("inMenu").checked });
/** Files that were pasted in Explorer, or chosen there in the right-click menu. */
function requested(r) {
  sources = r.files;
  destination = r.dest;
  mode = r.what.startsWith("move") ? "move" : "copy";
  by("conflict").value = "ask";
  by("originals").value = "bin";
  by("algorithm").value = "BLAKE3";
  render();
  if (r.what.endsWith(" to")) pick("destination");
  else startJob(null, true);
}
document.querySelectorAll("[data-theme]").forEach(
  (el) =>
    (el.onclick = () => {
      theme(el.dataset.theme);
      send("theme", { theme: el.dataset.theme });
    }),
);
document.querySelectorAll("[data-mode]").forEach(
  (el) =>
    (el.onclick = () => {
      mode = el.dataset.mode;
      render();
    }),
);
// Safe choices are kept for the next start. "Off" and "Delete for good" never are.
let choices = { algorithm: "BLAKE3", conflict: "ask", originals: "bin", workers: "0" };
function applyChoices(saved) {
  for (const [key, value] of Object.entries(saved || {}))
    if (key in choices && value !== "Off" && value !== "delete" && [...by(key).options].some((o) => o.value === value))
      choices[key] = value;
  for (const [key, value] of Object.entries(choices)) by(key).value = value;
}
for (const key of Object.keys(choices))
  by(key).onchange = () => {
    if (!["Off", "delete"].includes(by(key).value)) {
      choices[key] = by(key).value;
      send("choices", { choices });
    }
    render();
  };
let manifest = "", exportable = false, generation = 0;
let waitingCount = 0;
let queued = [], autoNext = false, queueJob = false, completedCopies = 0;
const listLabel = () => text("importList", manifest ? t("Remove list") : t("Load list"));
function setList(path) {
  manifest = path;
  by("expected").hidden = !!path;
  if (path) by("expected").value = "";
  by("listName").hidden = !path;
  by("listName").title = path;
  text("listName", leaf(path));
  listLabel();
  const known = {sha256:"SHA-256",sha512:"SHA-512",b3:"BLAKE3",md5:"MD5"}[path.split(".").pop().toLowerCase()];
  if (path && known && [...by("algorithm").options].some(el=>el.value===known)) by("algorithm").value = known;
  render();
}
by("importList").onclick = () => manifest ? setList("") : pick("manifest");
by("exportList").onclick = () => send("manifestSave", {algorithm:by("algorithm").value});

function showQueue() {
  drawQueue();
  if (!by("queue").open) by("queue").showModal();
}
function drawQueue() {
  const n = queued.length, rows = by("queueRows");
  if (waitingCount !== n) {
    waitingCount = n;
    send("waiting",{count:n});
  }
  const label = n ? t("Queue · {n}", { n }) : t("Queue");
  text("queueOpen", label);
  by("queueOpen").classList.toggle("waiting", n > 0);
  text("queueProgress", label);
  by("queueProgress").hidden = !n && !queueJob;
  text("queueTitle", t("Copy queue · {n} waiting", { n }));
  by("runQueue").disabled = !n || running || (!finished && sources.length > 0);
  by("holdQueue").hidden = !running || !queueJob || !n;
  text("holdQueue",autoNext ? t("Hold after current") : t("Continue after current"));
  text("queueState", running && queueJob
    ? (autoNext && n ? t("Next copy starts after success.") : t("Stopping after this copy."))
    : !n ? t("Add a verified copy from New transfer.")
    : !finished && sources.length ? t("Queue or clear your selection before starting.")
    : t("Ready · {n} completed in this session", { n: completedCopies }));
  rows.replaceChildren();
  queued.forEach((job, i) => {
    const card = document.createElement("div");
    card.className = "item";
    const action = (label,disabled,fn) => {
      const b = document.createElement("button");
      b.textContent = label;
      b.setAttribute("aria-label",t("{action} · copy {n}", { action: label, n: i + 1 }));
      b.disabled = disabled;
      b.onclick = () => {
        fn();
        drawQueue();
        const index = queued.indexOf(job);
        const row = rows.children[index < 0 ? Math.min(i, queued.length - 1) : index];
        const buttons = row ? [...row.querySelectorAll("button:enabled")] : [];
        // Avoid moving keyboard focus onto Remove after the last possible reorder.
        (buttons.find(el => el.textContent === label) ||
          buttons.find(el => el.textContent !== t("Remove")) || by("queueClose")).focus();
      };
      card.append(b);
    };
    action(t("Remove"),false,()=>queued.splice(i,1));
    action(t("Down"),i===n-1,()=>[queued[i+1],queued[i]]=[queued[i],queued[i+1]]);
    action(t("Up"),i===0,()=>[queued[i-1],queued[i]]=[queued[i],queued[i-1]]);
    const title = document.createElement("b"), route = document.createElement("div");
    title.textContent = (i+1) + " · " + leaf(job.sources[0]) + (job.sources.length>1 ? " +" + (job.sources.length-1) : "");
    route.className = "sub";
    route.textContent = job.algorithm + " · " + ({ask:t("Ask"),both:t("Keep both"),skip:t("Skip existing")})[job.conflict] + " → " + clean(job.destination);
    route.title = job.sources.join("\n") + "\n→ " + job.destination;
    card.append(title,route);
    rows.append(card);
  });
}
by("queueOpen").onclick = by("queueProgress").onclick = showQueue;
by("queueClose").onclick = () => by("queue").close();
by("holdQueue").onclick = () => {autoNext = !autoNext; drawQueue();};
by("enqueue").onclick = () => {
  if (mode !== "copy" || running || finished || !sources.length) return toast(t("Choose files for a copy first."));
  if (!destination) return pick("destination");
  const job = currentJob();
  if (job.algorithm === "Off" || job.conflict === "newer")
    return toast(t("Use verification and Ask, Skip or Keep both for queued copies."));
  queued.push(job);
  sources = [];
  render();
  drawQueue();
  toast(t("Copy queued · {n} waiting", { n: queued.length }));
};
by("runQueue").onclick = () => {
  if (running || !queued.length || (!finished && sources.length)) return;
  by("queue").close();
  autoNext = true;
  nextCopy();
};
// An older transfer can have another number of threads than the list offers.
function setWorkers(n) {
  const list = by("workers"), value = String(n);
  if (![...list.options].some((o) => o.value === value)) {
    const more = new Option("-", value);
    list.add(more);
    label(more.firstChild, keyed("{n} at once"), null, { n: value });
  }
  list.value = value;
}
function nextCopy() {
  const job = queued.shift();
  sources = job.sources;
  destination = job.destination;
  mode = "copy";
  by("algorithm").value = job.algorithm;
  by("conflict").value = job.conflict;
  setWorkers(job.workers);
  render();
  startJob(null,false,false,false,true);
  drawQueue();
}

function render() {
  const test = mode === "test",
    move = mode === "move",
    n = sources.length;
  document.querySelectorAll("[data-mode]").forEach((el) => {
    el.classList.toggle("active", el.dataset.mode === mode);
    el.setAttribute("aria-pressed", el.dataset.mode === mode);
  });
  by("target").hidden = by("collision").hidden = test;
  by("match").hidden = !test;
  by("after").hidden = !move;
  by("enqueue").hidden = mode !== "copy";
  const a = by("algorithm");
  if (a.value === "Off" && mode !== "copy") a.value = "BLAKE3";
  if (by("noCheck")) by("noCheck").disabled = mode !== "copy";
  by("list").hidden = !n;
  text(
    "srcTitle",
    n ? (n === 1 ? leaf(sources[0]) : tn("{n} items selected", n)) : t("Drop files or folders here"),
  );
  by("srcDesc").title = text("srcDesc", n ? sources[0] : t("Or paste from Explorer with Ctrl + V"));
  by("dest").title = text("dest", destination || t("Choose a folder"));
  text(
    "hint",
    move
      ? {
          bin: t("An original goes to the Recycle Bin only after its copy was read back and matched."),
          keep: t("Each copy is read back and compared. The originals stay where they are."),
          delete: t("An original is deleted only after its copy was read back and matched."),
        }[by("originals").value]
      : test
        ? manifest ? t("Select one folder and the list’s algorithm. Only listed files are checked.") : t("Calculate checksums without writing any files.")
        : a.value === "Off"
          ? t("The copies won’t be read back and compared.")
          : t("Each copy is read back from the drive and compared."),
  );
  text("go", test && manifest ? t("Verify list") : { copy: t("Start copy"), move: t("Start move"), test: t("Start test") }[mode]);
  icon(by("go"), "right");
}
function add(paths) {
  if (running || finished) return toast(t("Finish the current transfer first."));
  sources = [...new Set(sources.concat(paths))];
  render();
}
document.onkeydown = (e) => {
  if (
    e.ctrlKey &&
    e.key.toLowerCase() === "v" &&
    !e.target.closest("input,select,dialog") &&
    !running &&
    !finished
  ) {
    e.preventDefault();
    send("clipboard");
  }
};
let rows = [], moreRows = false, rowsRequest = 0, showingFiles = false;
// The report comes in parts: a transfer can have a million files.
function askRows(fresh) {
  if (fresh) {
    rows = [];
    moreRows = false;
  }
  send("rows", { kind: by("kind").value, offset: rows.length, request: ++rowsRequest });
}
function gotRows(v) {
  if (v.request !== rowsRequest || v.offset !== rows.length || showingFiles) return;
  rows.push(...v.rows);
  moreRows = v.more;
  drawRows();
}
function row(root, title, bad) {
  const el = document.createElement("div");
  el.className = "item";
  const put = (tag, s, cls = "") => {
    const child = document.createElement(tag);
    child.textContent = s;
    child.className = cls;
    el.append(child);
    return child;
  };
  root.append(el);
  return { put, title: () => put("b", title, bad ? "bad" : "") };
}
function drawRows() {
  const root = by("items"), kind = by("kind").value;
  root.replaceChildren();
  for (const r of rows) {
    const { put, title } = row(root, status(r.status) + " · " + leaf(r.source), r.status === "Failed");
    title();
    if (r.detail) put("div", r.detail, r.status === "Failed" ? "bad" : "sub");
    put("div", clean(r.source) + (r.target ? " → " + clean(r.target) : ""), "sub");
    if (r.hash) put("code", r.hash);
  }
  if (!rows.length) row(root, "").put("div", kind === "all" ? t("Nothing finished yet.") : t("No files of this kind."), "sub");
  by("more").hidden = !moreRows;
  text("shownCount", !rows.length ? "" : moreRows ? t("{n} shown, more below", { n: rows.length }) : t("{n} shown", { n: rows.length }));
}
function drawFiles(limit = 200) {
  const root = by("items");
  root.replaceChildren();
  text("detailTitle", t("Selection · {n}", { n: sources.length }));
  for (const [i, path] of sources.slice(0, limit).entries()) {
    const { put, title } = row(root, leaf(path));
    put("button", t("Remove")).onclick = () => {
      sources.splice(i, 1);
      render();
      drawFiles(limit);
    };
    title();
    put("div", clean(path), "sub");
  }
  by("more").hidden = sources.length <= limit;
  by("more").onclick = () => drawFiles(limit + 200);
}
function details(files) {
  showingFiles = files;
  by("clear").hidden = !files;
  by("reportTools").hidden = files;
  by("save").hidden = files || running;
  by("exportList").hidden = files || running || !exportable;
  if (files) drawFiles();
  else {
    text("detailTitle", t("File report"));
    by("more").onclick = () => askRows(false);
    // What needs attention comes first.
    by("kind").value = finished && stats?.failed ? "failed" : "all";
    askRows(true);
  }
  if (!by("details").open) by("details").showModal();
}
by("kind").onchange = () => askRows(true);
by("list").onclick = () => details(true);
by("clear").onclick = () => {
  sources = [];
  render();
  by("details").close();
};
by("report").onclick = () => details(false);
by("save").onclick = () => send("save", { algorithm: by("algorithm").value });
function confirmAction(q, why, fn) {
  text("question", q);
  text("explain", why);
  by("confirm").showModal();
  by("explain").scrollTop = 0;
  by("explain").tabIndex = by("explain").scrollHeight > by("explain").clientHeight ? 0 : -1;
  by("approve").onclick = () => {
    by("confirm").close();
    fn();
  };
}
function currentJob() {
  return {
    sources: [...sources],
    destination,
    workers: Number(by("workers").value),
    mode,
    algorithm: by("algorithm").value,
    conflict: by("conflict").value,
    originals: mode === "move" ? by("originals").value : "bin",
    expected: mode === "test" ? by("expected").value.trim() : "",
  };
}
const copiedLabel = () => (by("copied").firstChild.textContent = mode === "test" ? t("Tested") : t("Copied"));
function startJob(saved = null,automatic = false, audit = false, fromExplorer = false, queuedCopy = false) {
  if (running) return;
  const resume = saved?.id || null;
  if (!sources.length) return toast(t("Add files or folders first."));
  if (mode !== "test" && !destination) return pick("destination");
  const job = currentJob();
  if (mode==="copy" && job.algorithm==="Off" && job.conflict==="newer") return toast(t("Select verification to replace older files."));
  const list = mode==="test" && !audit && !resume ? manifest : "";
  if (list && sources.length!==1) return toast(t("Select exactly one folder for this checksum list."));
  const begin = () => {
    // Another transfer can have started while the question was open.
    if (running) return toast(t("Another transfer is active."));
    running = true;
    generation++;
    exportable = false;
    stats = null;
    text("percent", number(0, 1, "percent"));
    by("bar").style.width = "0%";
    by("bar").parentElement.setAttribute("aria-valuenow","0");
    for (const id of ["speed","amount","verified","count","phase","path","eta"]) text(id,"");
    queueJob = queuedCopy;
    if (!queueJob) autoNext = false;
    drawQueue();
    rechecking = audit;
    finished = paused = stopping = false;
    err = null;
    history = [];
    previous = rate = moving = silent = filesBefore = filesRate = 0;
    course = [[0, 0]];
    start = last = performance.now();
    by("home").hidden = by("again").hidden = by("retry").hidden = true;
    by("progress").hidden = by("pause").hidden = by("cancel").hidden = false;
    by("pause").disabled = by("cancel").disabled = false;
    text("pause", t("Pause"));
    icon(by("pause"), "pause");
    text("headline", t("Scanning files"));
    text("announcement", t("Transfer started"));
    by("pause").focus();
    text("summary", "");
    copiedLabel();
    by("line").setAttribute("d", "");
    by("area").setAttribute("d", "");
    by("each").setAttribute("d", "");
    const command = audit ? "recheck" : "start";
    send(command, { job, resume, revision: saved?.revision, fromExplorer, manifest:list || null });
    poll();
    timer = setInterval(poll, 180);
  };
  if (resume || (automatic && job.conflict==="ask" && job.algorithm==="BLAKE3")) begin();
  else if ((mode === "move" && job.originals === "delete") || job.conflict === "newer")
    confirmAction(
      job.originals === "delete" && mode === "move" ? t("Delete the originals after the move?") : t("Replace older files?"),
      (mode === "move" && job.originals === "delete"
        ? t("Each original is deleted for good once its copy was read back and matched. It won’t be in the Recycle Bin.") + "\n\n"
        : "") +
        (job.conflict === "newer"
          ? t("Older files with the same names go to a folder “Replaced files” in the destination.") + "\n\n"
          : "") +
        t("Destination") + "\n" +
        clean(destination),
      begin,
    );
  else begin();
}
by("go").onclick = () => startJob();
let historyRequest = 0, waitingHistory = null, olderJobs = null;
const jobIndex = new Map();
function filterJobs() {
  const query = by("jobSearch").value.trim().toLowerCase();
  const kind = by("jobType").value;
  let visible = 0;
  for (const {card, search} of jobIndex.values()) {
    card.hidden = (kind !== "all" && card.dataset.kind !== kind) || !search.includes(query);
    if (!card.hidden) visible++;
  }
  by("joblist").scrollTop = 0;
  const status = by("jobStatus");
  if (waitingHistory !== null || status.hasAttribute("data-error")) return;
  const count = jobIndex.size;
  text("jobStatus", !count ? t("No interrupted transfers or saved checksums.")
    : !visible ? t("No matches in loaded transfers.")
    : visible === count ? tn("{n} transfers loaded", count)
    : t("{n} of {all} loaded transfers shown", { n: visible, all: count }));
}
by("jobSearch").oninput = by("jobType").onchange = filterJobs;
function loadJobs(before) {
  if (running || waitingHistory !== null) return;
  const request = ++historyRequest;
  waitingHistory = request;
  by("jobStatus").removeAttribute("data-error");
  text("jobStatus", before ? t("Loading older transfers…") : t("Reading transfer history…"));
  by("olderJobs").disabled = true;
  by("joblist").setAttribute("aria-busy", "true");
  send("jobs", {request, before});
}
by("recovery").onclick = () => {
  if (running || by("jobs").open) return;
  waitingHistory = olderJobs = null;
  jobIndex.clear();
  by("joblist").replaceChildren();
  by("jobSearch").value = "";
  by("jobType").value = "all";
  by("olderJobs").hidden = true;
  by("jobs").showModal();
  loadJobs(null);
};
by("olderJobs").onclick = () => loadJobs(olderJobs);
function removeButton(id, why) {
  const b = document.createElement("button");
  b.textContent = t("Remove");
  b.onclick = () => confirmAction(t("Remove from the list?"), why, () => send("forget", {id}));
  return b;
}
/** Unfinished copies would stay behind, and only this entry knows of them. */
function leftover(id, why) {
  confirmAction(t("Remove only the entry?"), why + "\n\n" + t("The entry is still in the list. Connect the drive or close that program, and try again. If you remove only the entry, Hikyaku can’t find these copies any more. Their names end in “-partial”."),
    () => send("forget", {id, anyway: true}));
}
function forgot(id) {
  jobIndex.get(id)?.card.remove();
  jobIndex.delete(id);
  filterJobs();
  by("jobSearch").focus();
}
function recovery({jobs: rows, request, older, historyError}) {
  const dialog = by("jobs");
  if (running || (request != null && (!dialog.open || request !== waitingHistory))) return;
  const list = by("joblist");
  const append = request != null && olderJobs !== null;
  waitingHistory = null;
  list.setAttribute("aria-busy", "false");
  const more = by("olderJobs");
  more.disabled = false;
  if (historyError) {
    by("jobStatus").setAttribute("data-error", "");
    text("jobStatus", historyError);
    more.hidden = false;
    text("olderJobs", t("Retry"));
    return;
  }
  by("jobStatus").removeAttribute("data-error");
  text("olderJobs", t("Load older transfers"));
  if (!append) {
    list.replaceChildren();
    jobIndex.clear();
  }
  const previous = list.childElementCount;
  const canFocus = append && [more, document.body, dialog].includes(document.activeElement);
  olderJobs = older || null;
  more.hidden = !olderJobs;
  for (const {id,revision,job,files,completed,problem,closed,checkable} of rows) {
    const card = document.createElement("div");
    if (jobIndex.has(id)) continue;
    card.className = "item";
    card.setAttribute("role", "listitem");
    card.dataset.kind = problem ? "problem" : closed ? "closed" : "open";
    const kind = job?.mode === "move" ? t("Move||one transfer in the history") : t("Copy||one transfer in the history");
    const search = [id, problem, job && kind, job?.algorithm, job?.destination, ...(job?.sources || [])];
    jobIndex.set(id, {card, search: search.join(" ").toLowerCase()});
    if (problem) {
      card.tabIndex = 0;
      card.textContent = t("Unavailable") + " · " + id + " · " + problem;
      const actions = document.createElement("div");
      actions.className = "jobActions";
      actions.append(removeButton(id, t("This entry can’t be read. No files are changed. Unfinished copies of it, ending in “-partial”, may still be in its destination.")));
      card.prepend(actions);
      list.append(card);
      continue;
    }
    const button = document.createElement("button");
    button.textContent = closed ? t("Recheck") : t("Resume");
    button.hidden = closed && !checkable;
    const info = document.createElement("b");
    const algorithm = job.algorithm;
    info.textContent = [kind, algorithm === "Off" ? t("Not verified") : algorithm, closed ? tn("{n} files", files) : t("{n} of {all} finished", { n: completed, all: files })].join(" · ");
    const stamp = Number(id.split("-")[0]) / 1e6;
    if (stamp > 1e12 && stamp <= 8.64e15) {
      const when = document.createElement("time");
      when.dateTime = new Date(stamp).toISOString();
      when.textContent = moment(new Date(stamp));
      info.append(" · ", when);
    }
    const route = document.createElement("div");
    route.className = "sub";
    route.textContent = clean(job.sources[0]) + (job.sources.length > 1 ? " + " + (job.sources.length-1) : "") + " → " + clean(job.destination);
    const fullRoute = () => job.sources.map(clean).join("\n") + "\n→ " + clean(job.destination);
    const actions = document.createElement("div");
    actions.className = "jobActions";
    const row = list.childElementCount;
    button.id = "jobAction" + row;
    info.id = "jobInfo" + row;
    route.id = "jobRoute" + row;
    button.setAttribute("aria-labelledby", [button.id, info.id, route.id].join(" "));
    function recheckSaved() {
      confirmAction(t("Recheck the copies?"), fullRoute() + "\n\n" + t("Every copy is read and compared with its saved checksum. Nothing is changed."), () => {
        dialog.close();
        sources = job.sources;
        destination = job.destination;
        mode = "test";
        by("algorithm").value = algorithm;
        by("expected").value = "";
        render();
        startJob({id,revision}, false, true);
      });
    }
    actions.append(button, removeButton(id, fullRoute() + "\n\n" + (closed
      ? t("Only the entry goes, with its saved checksums. Copies and originals stay.")
      : t("The transfer can’t be resumed after this. Its unfinished copies are removed. Finished copies and originals stay."))));
    card.append(actions,info,route);
    button.onclick = () => {
      if (closed) return recheckSaved();
      const policy = {skip:t("Skip existing"),both:t("Keep both"),newer:t("Replace older files, keep them aside"),replace:t("Replace the files you approved, keep them aside")}[job.conflict];
      confirmAction(job.mode === "move" ? t("Resume move?") : t("Resume copy?"), fullRoute() + "\n\n" + policy + " · " + algorithm +
        (job.mode==="move" ? "\n" + {bin:t("Originals go to the Recycle Bin once their copies are proven."),delete:t("Originals are deleted for good once their copies are proven."),keep:t("Originals stay where they are.")}[job.originals || "bin"] : "") +
        "\n" + t("Finished files are kept. Everything else is copied."), () => {
          dialog.close();
          sources = job.sources;
          destination = job.destination;
          mode = job.mode;
          setWorkers(job.workers);
          by("originals").value = job.originals || "bin";
          // Replace is a saved decision, never a selectable policy for a new job.
          // Resume reads the approved identities and policy from the native journal.
          by("conflict").value = job.conflict === "replace" ? "ask" : job.conflict;
          by("algorithm").value = algorithm;
          render();
          startJob({id,revision});
        });
    };
    list.append(card);
  }
  if (!dialog.open) dialog.showModal();
  const scroll = list.scrollTop;
  filterJobs();
  if (append) {
    list.scrollTop = scroll;
    const first = Array.from(list.children).slice(previous).find(card => !card.hidden);
    const focus = first?.querySelector("button") || first || (olderJobs ? more : by("jobSearch"));
    if (canFocus) focus.focus();
  }
}
const reads = () => mode !== "test" && by("algorithm").value !== "Off";
function poll() {
  send("stats", { generation, paused, verify: reads() });
}
by("pause").onclick = () => {
  paused = !paused;
  send("pause", { on: paused });
  if (paused) pausedAt = performance.now();
  else {
    start += performance.now() - pausedAt;
    last = performance.now();
  }
  text("pause", paused ? t("Resume") : t("Pause"));
  icon(by("pause"), paused ? "play" : "pause");
};
by("cancel").onclick = () =>
  confirmAction(
    t("Stop transfer?"),
    t("Finished files stay. You can go on later from Recovery."),
    () => {
      if (!running) return;
      stopping = true;
      autoNext = false;
      send("cancel");
      by("cancel").disabled = true;
      by("pause").disabled = true;
      text("headline", t("Stopping…"));
    },
  );
by("again").onclick = () => {
  finished = false;
  by("home").hidden = false;
  by("progress").hidden = true;
  sources = [];
  by("expected").value = "";
  mode = "copy";
  applyChoices();
  setList("");
  fly(0);
  text("headline", t("New transfer"));
  text("announcement", "");
  render();
  by("files").focus();
};
function size(n) {
  let i = 0;
  while (n >= 1024 && i < 5) {
    i++;
    n /= 1024;
  }
  const s = { n: number(n, i && n < 100 ? 1 : 0) };
  return [t("{n} B", s), t("{n} KiB", s), t("{n} MiB", s), t("{n} GiB", s), t("{n} TiB", s), t("{n} PiB", s)][i];
}
const speed = (n) => t("{size}/s", { size: size(n) });
function duration(seconds) {
  return seconds >= 3600
    ? t("{h}h {m}m", { h: Math.floor(seconds / 3600), m: Math.floor((seconds % 3600) / 60) })
    : seconds < 60
    ? t("{s}s", { s: Math.ceil(seconds) })
    : t("{m}m {s}s", { m: Math.floor(seconds / 60), s: Math.ceil(seconds % 60) });
}
// The crane in the header is as far as the transfer is.
const fly = (percent) => by("crane").style.setProperty("--way", percent ? percent * 2.3 - 110 + "px" : "0px");
function farewell(f) {
  if (!f) return "";
  const kind = by("originals").value;
  return sentences(
    f.gone && (kind === "delete" ? tn("{n} originals deleted.", f.gone) : tn("{n} originals are in the Recycle Bin.", f.gone)),
    f.kept && tn("{n} originals stay where they are.", f.kept),
    f.kept && kind !== "keep" && f.why,
  );
}
/** A line of the graph, as high as its own highest point allows. */
function curve(values) {
  const peak = Math.max(1, ...values);
  return "M" + values.map((v, i) => [(700 * i) / Math.max(12, values.length - 1), 84 - (80 * v) / peak]).join(" L");
}
/** What is left, at the speed of the last 40 seconds. Drives that freeze again and again freeze in what is left, too. */
function timeLeft(left) {
  const [then, before] = course[0], [now, done] = course.at(-1);
  const pace = (done - before) / (now - then);
  if (now - then < 1 || !(pace > 0)) return "";
  const seconds = (Math.max(0, left) / pace) * (1 + silent / moving);
  return seconds > 86400 ? t("More than a day left") : t("{time} left", { time: duration(seconds) });
}
function update(s) {
  const grown = !stats || stats.size !== s.size;
  stats = s;
  const now = performance.now(),
    dt = (now - last) / 1000,
    done = s.bytes + s.checked,
    verify = reads();
  const elapsed = ((paused ? pausedAt : now) - start) / 1000;
  const ended = s.success + s.failed + s.skipped;
  if (paused) previous = done;
  if (!paused && !stopping && dt > 0.12) {
    const instant = (done - previous) / dt;
    previous = done;
    last = now;
    rate = s.silent ? 0 : rate ? rate * 0.62 + instant * 0.38 : instant;
    // Small ones end many at a time, so this needs a longer look.
    filesRate = filesRate * 0.9 + ((ended - filesBefore) / dt) * 0.1;
    filesBefore = ended;
    if (s.silent) silent += dt;
    else {
      moving += dt;
      course.push([moving, s.work[0]]);
      while (moving - course[0][0] > 40) course.shift();
    }
    history.push([instant, filesRate]);
    if (history.length > 90) history.shift();
    if (history.length > 1) {
      const path = curve(history.map((h) => h[0]));
      by("line").setAttribute("d", path);
      by("area").setAttribute("d", path + " V85 H0 Z");
      by("each").setAttribute("d", filesRate >= 1 || s.count > 9 ? curve(history.map((h) => h[1])) : "");
    }
  }
  const waiting = s.silent && !finished && !paused && !stopping;
  const percent = finished && !err ? 100 : s.work[1] ? Math.min(99.9, (s.work[0] * 100) / s.work[1]) : 0;
  text("percent", number(percent / 100, 1, "percent"));
  by("bar").style.width = percent + "%";
  fly(Math.max(1, percent));
  by("bar").parentElement.setAttribute("aria-valuenow",percent.toFixed(1));
  text(
    "speed",
    finished ? speed(s.bytes / Math.max(0.001, elapsed)) : stopping ? "—" : paused ? t("Paused") : waiting ? "—" : speed(rate),
  );
  text("amount", size(s.bytes) + " / " + size(s.total));
  text("verified", verify ? size(s.checked) : "—");
  text("count", number(s.success + s.failed + s.skipped) + " / " + number(s.count));
  text(
    "eta",
    finished
      ? t("in {time} s", { time: number(elapsed, 2) })
      : paused || stopping
        ? ""
        : waiting
          ? t("Waiting for the drive")
          : timeLeft(s.work[1] - s.work[0]),
  );
  const title = finished
    ? err === "Stopped"
      ? t("Transfer stopped")
      : err || s.failed
        ? t("Needs attention")
        : s.skipped
          ? t("Finished with skips")
          : mode === "test"
            ? (rechecking ? t("The copies are intact") : t("Test complete"))
            : t("Transfer complete")
    : stopping
      ? t("Stopping…")
      : paused
        ? t("Paused")
        : s.phase[1] || t("Scanning");
  text("headline", title);
  // Keep changing per-file phases and throughput out of the live region.
  text("announcement", finished || stopping || paused ? title : t("Transfer started"));
  text(
    "phase",
    finished
      ? (err === "Stopped" ? t("Stopped") : err) || [t("{n} successful", { n: s.success }), t("{n} skipped", { n: s.skipped }), t("{n} failed", { n: s.failed })].join("   ·   ")
      : waiting
        ? t("The drive isn’t answering. Hikyaku waits, then goes on.")
        : s.eased
          ? t("Fewer files at once, because the drive stalled")
          : filesRate >= 10 && !paused && !stopping
            ? t("Many small files · {n} per second", { n: number(filesRate) })
            : s.phase[1] || t("Preparing"),
  );
  by("phase").classList.toggle("bad", !!err || !!s.failed);
  by("phase").title = by("phase").textContent;
  by("path").classList.toggle("words", finished);
  by("path").title = text(
    "path",
    finished ? (s.failed ? s.problem || t("See the file report") : farewell(s.farewell)) : clean(s.phase[0]),
  );
  text("summary", (by("algorithm").value === "Off" ? t("Not verified") : by("algorithm").value) + (s.reused ? "  ·  " + t("{size} were already there", { size: size(s.reused) }) : ""));
  by("retry").hidden = !finished || !s.failed || mode === "test" || rechecking;
  if (by("details").open && !showingFiles && grown && !moreRows) askRows(false);
}
by("retry").onclick = () => send("retry");
function retry(saved) {
  if (running || !finished) return;
  if (!saved) return toast(t("This transfer isn’t in Recovery any more. Start it again."));
  startJob(saved);
}
function dismiss(what) {
  by("chooser").close();
  send(what);
  pending = null;
}
by("windows").onclick = () => dismiss("explorer");
by("dismiss").onclick = () => dismiss("dismiss");
by("chooser").oncancel = () => dismiss("dismiss");
function choose(policy) {
  send("accept", { policy });
}
function accepted(policy,valid) {
  const p = pending;
  if (!p) return;
  // A question about another transfer must not outlive this one.
  for (const id of ["chooser", "confirm"]) if (by(id).open) by(id).close();
  pending = null;
  if (!valid) return toast(t("Clipboard or Explorer folder changed. Paste again."));
  if (finished) by("again").click();
  sources = p.paste;
  destination = p.dest;
  mode = p.cut ? "move" : "copy";
  by("conflict").value = policy;
  by("originals").value = "bin";
  by("algorithm").value = "BLAKE3";
  render();
  startJob(null, Boolean(p.auto && policy==="ask" && by("shell").value==="auto"), false, true);
}
by("choose").onclick = () => choose("ask");
by("older").onclick = () => choose("newer");
function resolveConflict(choice) {
  by("conflicts").close();
  send("resolve",{choice});
}
document.querySelectorAll("[data-choice]").forEach(el=>el.onclick=()=>resolveConflict(el.dataset.choice));
by("conflicts").oncancel = (event) => {event.preventDefault();resolveConflict("cancel")};
function showConflicts({collisions: rows, count, same, moving}) {
  text("duplicates", tn("{n} files already exist", count));
  document.querySelector('[data-choice="replace"]').hidden=same || by("algorithm").value==="Off";
  text("collisionInfo",sentences(
    t("Choose for all listed files. Keep both adds a number to the incoming file."),
    same?t("A file cannot replace itself."):by("algorithm").value==="Off"?t("Replacement requires verification."):t("Replace keeps the old versions in a folder “Replaced files” in the destination."),
    moving&&t("Skipped originals stay where they are.")));
  const list=by("duplicatesList");
  list.replaceChildren();
  for(const r of rows){
    const card=document.createElement("div");
    card.className="item";
    card.setAttribute("role","listitem");
    const name=document.createElement("b");
    name.textContent=clean(r.target);
    const info=document.createElement("div");
    info.className="sub";
    info.textContent=t("Existing {old} · Incoming {new} from {path}", {old:size(r.existing),new:size(r.incoming),path:clean(r.source)});
    card.append(name,info);
    list.append(card);
  }
  if (count > rows.length) {
    const more = document.createElement("div");
    more.className = "item sub";
    more.textContent = t("And {n} more.", { n: count - rows.length });
    list.append(more);
  }
  by("conflicts").showModal();
  list.scrollTop = 0;
}
by("language").onchange = () => send("language", { language: by("language").value });
/** Another language was chosen: everything that is on the page now says it again. */
function relabel(w) {
  speak(w);
  shellHelp();
  listLabel();
  copiedLabel();
  if (shownUpdates) updateSettings(shownUpdates);
  render();
  if (waitingCount || queueJob) drawQueue();
  text("pause", paused ? t("Resume") : t("Pause"));
  icon(by("pause"), paused ? "play" : "pause");
  if (!running && !finished) text("headline", t("New transfer"));
  else if (stats) update(stats);
}
window.receive = (v) => {
  if (v.confirmExit) {
    if (!by("confirm").open) confirmAction(t("Leave the queue?"), tn("{n} waiting copies will leave the queue. No files will be changed.", queued.length), () => send("exitQueue"));
  } else if (v.updates) updateSettings(v.updates);
  else if (v.words) relabel(v.words);
  else if (!v.init && "explorer" in v) inExplorer(v.explorer);
  else if (v.licences) {
    text("licenceText", v.licences);
    if (!by("licences").open) by("licences").showModal();
  }
  else if (v.init) {
    const group = (name, names) => {
      const g = document.createElement("optgroup");
      label(g, name, "label");
      for (const n of names) g.append(new Option(n, n));
      by("algorithm").add(g);
    };
    const best = ["BLAKE3", "SHA-256", "SHA-512", "MD5"].filter((n) => v.init.includes(n));
    group(keyed("Usual||kinds of checksums"), best);
    group(keyed("All others||kinds of checksums"), v.init.filter((n) => !best.includes(n)));
    const off = new Option("-", "Off");
    off.id = "noCheck";
    label(off.firstChild, keyed("Off · don’t check the copies"));
    by("algorithm").add(off);
    theme(v.theme);
    by("language").value = v.language || "";
    if (by("language").selectedIndex < 0) by("language").value = "";
    applyChoices(v.choices);
    if (v.add?.length) add(v.add);
    else render();
    if (v.warn) toast(v.warn);
    inExplorer(v.explorer);
    if (v.request) requested(v.request);
    else if (v.settings) by("gear").click();
  } else if (v.collisions) {
    if (stopping || !running) return send("resolve", {choice:"cancel"});
    showConflicts(v);
  }
  else if ("accepted" in v) accepted(v.policy,v.accepted);
  else if (v.jobs || v.historyError) recovery(v);
  else if (v.paste) {
    pending = v;
    if (v.auto && by("shell").value === "auto" &&
        !running && (finished || !sources.length) && !document.querySelector("dialog[open]")) {
      choose("ask");
      return;
    }
    pending.auto=false;
    text(
      "route",
      v.paste[0] + (v.paste.length > 1 ? " " + t("+ {n} more", { n: v.paste.length - 1 }) : "") + "\n→ " + v.dest,
    );
    text("choose", v.cut ? t("Hikyaku · Move and verify") : t("Hikyaku · Copy and verify"));
    icon(by("choose"), "shield");
    by("chooser").showModal();
  } else if (v.manifest) {
    if (mode==="test" && !running && !finished) setList(v.manifest);
  } else if (v.rows) gotRows(v);
  else if (v.leftover) leftover(v.leftover, v.why);
  else if (v.forgot) forgot(v.forgot);
  else if ("retry" in v) retry(v.retry);
  else if ("over" in v) by("paths").classList.toggle("over", v.over && !running && !finished);
  else if (v.add || v.dest) {
    if (v.add?.length) add(v.add);
    if (v.dest && !running && !finished) {
      destination = v.dest;
      render();
    }
    if (v.warn) toast(v.warn);
  } else if (v.warn) toast(v.warn);
  else if (v.done) {
    clearInterval(timer);
    if (by("confirm").open) by("confirm").close();
    if (by("conflicts").open) by("conflicts").close();
    running = false;
    finished = true;
    err = v.error;
    exportable = !!v.exportable;
    if (queueJob) {
      const success = v.clean === true && !err && !stopping;
      if (success) completedCopies++;
      if (success && autoNext && queued.length && !document.querySelector("dialog[open]")) {
        nextCopy();
        return;
      }
      autoNext = false;
      if (queued.length) toast(t("Queue held · {n} waiting", { n: queued.length }));
      drawQueue();
    }
    // Results can still change at the end: a verified file becomes a moved one.
    if (by("details").open && !showingFiles) details(false);
    by("again").hidden = false;
    if ([document.body, by("pause"), by("cancel")].includes(document.activeElement)
        && !document.querySelector("dialog[open]")) by("again").focus();
    by("pause").hidden = by("cancel").hidden = true;
    poll();
  } else if (v.stats && (v.generation == null || v.generation === generation)) update(v.stats);
};
send("ready");

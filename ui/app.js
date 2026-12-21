"use strict";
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
  report = [],
  pending,
  err,
  stats,
  limit = 100,
  timer,
  toastTimer;
let start, last, previous, history, rate, ticks, pausedAt;
const clean = (p) =>
  String(p || "")
    .replace(/^\\\\\?\\UNC\\/, "\\\\")
    .replace(/^\\\\\?\\/, "");
const leaf = (p) => clean(p).split(/[\\/]/).pop();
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
  if (!["pine", "dusk", "snow"].includes(t)) t = "pine";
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
function updateSettings(u) {
  by("autoCheck").checked = u.automatic;
  by("remind").checked = u.reminders;
  by("autoCheck").disabled = by("remind").disabled = !!u.storageError;
  by("settingsWarning").hidden = !u.storageError;
  text("settingsWarning", u.storageError ? u.storageError + " Automatic checks and reminders are paused." : "");
  by("checkNow").disabled = u.busy;
  text("installed", "Hikyaku " + u.version + " · Installed");
  text("checkNow", u.busy ? "Checking…" : "Check now");
  by("viewRelease").hidden = !u.newer;
  by("updatesOpen").classList.toggle("available", u.newer);
  text("updatesOpen", u.newer ? "Update available" : "Check for updates");
  text("releaseStatus", u.busy ? "Checking GitHub Releases…" :
    u.error || (u.stale ? "Saved result expired. Check again for the latest version." :
    u.newer ? "Version " + u.latest + " is available." :
    !u.checked ? "Ready to check GitHub Releases." :
    !u.latest ? "No public stable release found." : "You’re up to date."));
  const checked = new Date(u.checked * 1000);
  text("lastCheck", u.checked && Number.isFinite(checked.getTime()) ? "Last successful check " + checked.toLocaleString() : "");
}
by("shell").onchange = (e) => {
  const setting = e.target.value;
  text("shellHelp", setting === "auto"
    ? "Copies and cuts start automatically. Moves retain originals under recovery names. You choose how to handle conflicts. Resets on exit."
    : "Applies to supported folders while Hikyaku is open or minimized. Resets on exit.");
  send("shell", { on: setting !== "off", auto: setting === "auto" });
};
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
by("algorithm").onchange = render;
let manifest = "", exportable = false, generation = 0;
let waitingCount = 0;
let queued = [], autoNext = false, queueJob = false, completedCopies = 0;
function setList(path) {
  manifest = path;
  by("expected").hidden = !!path;
  if (path) by("expected").value = "";
  by("listName").hidden = !path;
  by("listName").title = path;
  text("listName", leaf(path));
  text("importList", path ? "Remove list" : "Load list");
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
  const label = n ? "Queue · " + n : "Queue";
  text("queueOpen", label);
  by("queueOpen").classList.toggle("waiting", n > 0);
  text("queueProgress", label);
  by("queueProgress").hidden = !n && !queueJob;
  text("queueTitle", "Copy queue · " + n + " waiting");
  by("runQueue").disabled = !n || running || (!finished && sources.length > 0);
  by("holdQueue").hidden = !running || !queueJob || !n;
  text("holdQueue",autoNext ? "Hold after current" : "Continue after current");
  text("queueState", running && queueJob
    ? (autoNext && n ? "Next copy starts after success." : "Stopping after this copy.")
    : !n ? "Add a verified copy from New transfer."
    : !finished && sources.length ? "Queue or clear your selection before starting."
    : "Ready · " + completedCopies + " completed in this session");
  rows.replaceChildren();
  queued.forEach((job, i) => {
    const card = document.createElement("div");
    card.className = "item";
    const action = (label,disabled,fn) => {
      const b = document.createElement("button");
      b.textContent = label;
      b.setAttribute("aria-label",label + " · copy " + (i+1));
      b.disabled = disabled;
      b.onclick = () => {
        fn();
        drawQueue();
        const index = queued.indexOf(job);
        const row = rows.children[index < 0 ? Math.min(i, queued.length - 1) : index];
        const buttons = row ? [...row.querySelectorAll("button:enabled")] : [];
        // Avoid moving keyboard focus onto Remove after the last possible reorder.
        (buttons.find(el => el.textContent === label) ||
          buttons.find(el => el.textContent !== "Remove") || by("queueClose")).focus();
      };
      card.append(b);
    };
    action("Remove",false,()=>queued.splice(i,1));
    action("Down",i===n-1,()=>[queued[i+1],queued[i]]=[queued[i],queued[i+1]]);
    action("Up",i===0,()=>[queued[i-1],queued[i]]=[queued[i],queued[i-1]]);
    const title = document.createElement("b"), route = document.createElement("div");
    title.textContent = (i+1) + " · " + leaf(job.sources[0]) + (job.sources.length>1 ? " +" + (job.sources.length-1) : "");
    route.className = "sub";
    route.textContent = job.algorithm + " · " + ({ask:"Ask",both:"Keep both",skip:"Skip existing"})[job.conflict] + " → " + clean(job.destination);
    route.title = job.sources.join("\n") + "\n→ " + job.destination;
    card.append(title,route);
    rows.append(card);
  });
}
by("queueOpen").onclick = by("queueProgress").onclick = showQueue;
by("queueClose").onclick = () => by("queue").close();
by("holdQueue").onclick = () => {autoNext = !autoNext; drawQueue();};
by("enqueue").onclick = () => {
  if (mode !== "copy" || running || finished || !sources.length) return toast("Choose files for a copy first.");
  if (!destination) return pick("destination");
  const job = currentJob();
  if (!job) return;
  if (job.algorithm === "Off" || job.conflict === "newer")
    return toast("Use verification and Ask, Skip or Keep both for queued copies.");
  queued.push(job);
  sources = [];
  render();
  drawQueue();
  toast("Copy queued · " + queued.length + " waiting");
};
by("runQueue").onclick = () => {
  if (running || !queued.length || (!finished && sources.length)) return;
  by("queue").close();
  autoNext = true;
  nextCopy();
};
function nextCopy() {
  const job = queued.shift();
  sources = job.sources;
  destination = job.destination;
  mode = "copy";
  by("algorithm").value = job.algorithm;
  by("conflict").value = job.conflict;
  by("workers").value = job.workers;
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
  by("enqueue").hidden = mode !== "copy";
  const a = by("algorithm");
  if (a.value === "Off" && mode !== "copy") a.value = "BLAKE3";
  if (a.lastChild) a.lastChild.disabled = mode !== "copy";
  by("list").hidden = !n;
  text(
    "srcTitle",
    n ? (n === 1 ? leaf(sources[0]) : n + " items selected") : "Drop files or folders here",
  );
  by("srcDesc").title = text("srcDesc", n ? sources[0] : "Or paste from Explorer with Ctrl + V");
  by("dest").title = text("dest", destination || "Choose a folder");
  text(
    "hint",
    move
      ? "Verified move keeps a recovery copy beside each original."
      : test
        ? manifest ? "Select one folder and the list’s algorithm. Only listed files are checked." : "Calculate checksums without writing any files."
        : a.value === "Off"
          ? "Read-back is off. Copies will be unverified."
          : "Read back each copy and compare its checksum.",
  );
  text("go", test && manifest ? "Verify list" : "Start " + mode);
  icon(by("go"), "right");
}
function add(paths) {
  if (running || finished) return toast("Finish the current transfer first.");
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
function details(files) {
  const root = by("items");
  root.replaceChildren();
  const data = files ? sources : report;
  const rowCount = files ? data.length : stats?.size || 0;
  text("detailTitle", (files ? "Selection" : "File report") + " · " + rowCount);
  by("clear").hidden = !files;
  by("save").hidden = files || running;
  by("exportList").hidden = files || running || !exportable;
  by("more").hidden = rowCount <= limit;
  by("more").onclick = () => {
    limit += 100;
    if (!files && report.length < Math.min(limit, rowCount)) poll();
    else details(files);
  };
  for (const [i, r] of data.slice(0, limit).entries()) {
    const row = document.createElement("div");
    row.className = "item";
    function put(tag, s, cls = "") {
      const el = document.createElement(tag);
      el.textContent = s;
      el.className = cls;
      row.append(el);
      return el;
    }
    if (files) {
      put("button", "Remove").onclick = () => {
        sources.splice(i, 1);
        render();
        details(true);
      };
      put("b", leaf(r));
      put("div", r, "sub");
    } else {
      put("b", r.status + " · " + leaf(r.source), r.status === "Failed" ? "bad" : "");
      put("div", clean(r.source) + (r.target ? " → " + clean(r.target) : ""), "sub");
      if (r.hash) put("code", r.hash);
      if (r.detail) put("div", r.detail, "sub");
    }
    root.append(row);
  }
  if (!by("details").open) by("details").showModal();
}
by("list").onclick = () => {
  limit = 100;
  details(true);
};
by("clear").onclick = () => {
  sources = [];
  render();
  by("details").close();
};
by("report").onclick = () => {
  limit = 100;
  details(false);
};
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
  const workers = Number(by("workers").value);
  if (!Number.isSafeInteger(workers) || workers < 0)
    return toast("Enter a whole number of workers in Settings.");
  return {
    sources: [...sources],
    destination,
    workers,
    mode,
    algorithm: by("algorithm").value,
    conflict: by("conflict").value,
    expected: mode === "test" ? by("expected").value.trim() : "",
  };
}
function startJob(saved = null,automatic = false, audit = false, fromExplorer = false, queuedCopy = false) {
  if (running) return;
  const resume = saved?.id || null;
  if (!sources.length) return toast("Add files or folders first.");
  if (mode !== "test" && !destination) return pick("destination");
  const job = currentJob();
  if (!job) return;
  if (mode==="copy" && job.algorithm==="Off" && job.conflict==="newer") return toast("Select verification to replace older files.");
  const list = mode==="test" && !audit && !resume ? manifest : "";
  if (list && sources.length!==1) return toast("Select exactly one folder for this checksum list.");
  const begin = () => {
    running = true;
    generation++;
    exportable = false;
    stats = null;
    text("percent", "0.0%");
    by("bar").style.width = "0%";
    by("bar").parentElement.setAttribute("aria-valuenow","0");
    for (const id of ["speed","amount","verified","count","phase","path","eta"]) text(id,"");
    queueJob = queuedCopy;
    if (!queueJob) autoNext = false;
    drawQueue();
    rechecking = audit;
    finished = paused = stopping = false;
    report = [];
    err = null;
    history = [];
    previous = rate = ticks = 0;
    limit = 100;
    start = last = performance.now();
    by("home").hidden = by("again").hidden = true;
    by("progress").hidden = by("pause").hidden = by("cancel").hidden = false;
    by("pause").disabled = by("cancel").disabled = false;
    text("pause", "Pause");
    icon(by("pause"), "pause");
    text("headline", "Scanning files");
    text("announcement", "Transfer started");
    by("pause").focus();
    text("summary", "");
    by("copied").firstChild.textContent = mode === "test" ? "Tested" : "Copied";
    by("line").setAttribute("d", "");
    by("area").setAttribute("d", "");
    const command = audit === "inspect" ? "inspect" : audit ? "recheck" : "start";
    send(command, { job, resume, revision: saved?.revision, fromExplorer, manifest:list || null });
    poll();
    timer = setInterval(poll, 180);
  };
  if (resume || (automatic && job.conflict==="ask" && job.algorithm==="BLAKE3")) begin();
  else if (mode === "move" || (mode === "copy" && job.conflict === "newer"))
    confirmAction(
      mode === "move" ? "Move with recovery?" : "Replace older files?",
      (mode === "move"
        ? "Each verified source is renamed beside its original location. This keeps a recovery copy and uses space on the source drive. Folders remain.\n\n"
        : "") +
        (job.conflict === "newer"
          ? "Existing older versions will be kept beside the new files.\n\n"
          : "") +
        "Destination\n" +
        destination,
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
  text("jobStatus", !count ? "No interrupted transfers or saved checksums."
    : !visible ? "No matches in loaded transfers."
    : visible === count ? count + (count === 1 ? " transfer loaded" : " transfers loaded")
    : visible + " of " + count + " loaded transfers shown");
}
by("jobSearch").oninput = by("jobType").onchange = filterJobs;
function loadJobs(before) {
  if (running || waitingHistory !== null) return;
  const request = ++historyRequest;
  waitingHistory = request;
  by("jobStatus").removeAttribute("data-error");
  text("jobStatus", before ? "Loading older transfers…" : "Reading transfer history…");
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
    text("olderJobs", "Retry");
    return;
  }
  by("jobStatus").removeAttribute("data-error");
  text("olderJobs", "Load older transfers");
  if (!append) {
    list.replaceChildren();
    jobIndex.clear();
  }
  const previous = list.childElementCount;
  const canFocus = append && [more, document.body, dialog].includes(document.activeElement);
  olderJobs = older || null;
  more.hidden = !olderJobs;
  for (const {id,revision,job,files,completed,problem,recheck,inspectable} of rows) {
    const card = document.createElement("div");
    if (jobIndex.has(id)) continue;
    card.className = "item";
    card.setAttribute("role", "listitem");
    card.dataset.kind = problem ? "problem" : recheck ? "closed" : "open";
    const search = [id, problem, job?.mode, job?.algorithm, job?.destination, ...(job?.sources || [])];
    jobIndex.set(id, {card, search: search.join(" ").toLowerCase()});
    if (problem) {
      card.tabIndex = 0;
      card.textContent = "Unavailable · " + id + " · " + problem;
      list.append(card);
      continue;
    }
    const button = document.createElement("button");
    button.textContent = recheck ? "Recheck" : "Resume";
    const info = document.createElement("b");
    const algorithm = job.algorithm === "Off" ? "BLAKE3" : job.algorithm;
    info.textContent = [job.mode === "move" ? "Move" : "Copy", algorithm, recheck ? files + " verified" : completed + " / " + files + " finished"].join(" · ");
    const stamp = Number(id.split("-")[0]) / 1e6;
    if (stamp > 1e12 && stamp <= 8.64e15) {
      const when = document.createElement("time");
      when.dateTime = new Date(stamp).toISOString();
      when.textContent = new Date(stamp).toLocaleString(undefined,{dateStyle:"medium",timeStyle:"short"});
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
    function inspectSaved(interrupted) {
      const message = interrupted
        ? "Only paths with saved checksums will be checked. A planned backup or retained original may still be at its original name. No files will be moved and the job will stay interrupted."
        : "Check verified destinations, retained originals and previous versions with recorded checksums. Nothing will be changed.";
      confirmAction(interrupted ? "Inspect interrupted job?" : "Recheck saved checksums?",
        fullRoute() + "\n\n" + message, () => {
          dialog.close();
          sources = job.sources;
          destination = job.destination;
          mode = "test";
          by("algorithm").value = algorithm;
          by("expected").value = "";
          render();
          startJob({id,revision}, false, interrupted ? "inspect" : true);
        });
    }
    if (!recheck && inspectable) {
      const inspect = document.createElement("button");
      inspect.id = "jobInspect" + row;
      inspect.textContent = "Inspect";
      inspect.setAttribute("aria-labelledby", [inspect.id, info.id, route.id].join(" "));
      inspect.onclick = () => inspectSaved(true);
      actions.append(inspect);
    }
    actions.append(button);
    card.append(actions,info,route);
    button.onclick = () => {
      if (recheck) return inspectSaved(false);
      const policy = {skip:"Skip existing",both:"Keep both",newer:"Replace older and retain backups",replace:"Replace previously approved files and keep backups"}[job.conflict];
      confirmAction("Resume " + job.mode + "?", fullRoute() + "\n\n" + policy + " · " + algorithm +
        (job.mode==="move" ? "\nVerified sources are renamed to recovery copies." : "") +
        "\nCompleted files with saved checksums are rechecked before unfinished transfers begin.", () => {
          dialog.close();
          sources = job.sources;
          destination = job.destination;
          mode = job.mode;
          by("workers").value = job.workers;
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
function poll() {
  send("stats", { generation, offset: report.length, rows: report.length < Math.max(500, limit) });
}
by("pause").onclick = () => {
  paused = !paused;
  send("pause", { on: paused });
  if (paused) pausedAt = performance.now();
  else {
    start += performance.now() - pausedAt;
    last = performance.now();
  }
  text("pause", paused ? "Resume" : "Pause");
  icon(by("pause"), paused ? "play" : "pause");
};
by("cancel").onclick = () =>
  confirmAction(
    "Stop transfer?",
    "Completed files stay in place. Resume unfinished copies from Recovery after starting a new transfer.",
    () => {
      if (!running) return;
      stopping = true;
      autoNext = false;
      send("cancel");
      by("cancel").disabled = true;
      by("pause").disabled = true;
      text("headline", "Stopping…");
    },
  );
by("again").onclick = () => {
  finished = false;
  by("home").hidden = false;
  by("progress").hidden = true;
  sources = [];
  by("expected").value = "";
  mode = "copy";
  by("conflict").value = "ask";
  setList("");
  text("headline", "New transfer");
  text("announcement", "");
  render();
  by("files").focus();
};
const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
function size(n) {
  let i = 0;
  while (n >= 1024 && i < 5) {
    i++;
    n /= 1024;
  }
  return n.toFixed(i && n < 100 ? 1 : 0) + " " + units[i];
}
function duration(seconds) {
  return seconds < 60
    ? Math.ceil(seconds) + "s"
    : Math.floor(seconds / 60) + "m " + Math.ceil(seconds % 60) + "s";
}
function update(s) {
  stats = s;
  if (s.offset === report.length) report.push(...s.rows);
  const now = performance.now(),
    dt = (now - last) / 1000,
    done = s.bytes + s.checked,
    verify = mode !== "test" && by("algorithm").value !== "Off",
    total = s.total * (verify ? 2 : 1);
  const elapsed = ((paused ? pausedAt : now) - start) / 1000;
  if (paused) previous = done;
  if (!paused && !stopping && dt > 0.12) {
    const instant = (done - previous) / dt;
    previous = done;
    last = now;
    rate = rate ? rate * 0.62 + instant * 0.38 : instant;
    history.push(instant);
    if (history.length > 90) history.shift();
    const peak = Math.max(1, ...history);
    const points = history.map((v, i) => [
      (700 * i) / Math.max(12, history.length - 1),
      84 - (80 * v) / peak,
    ]);
    if (points.length > 1) {
      const path = "M" + points.join(" L");
      by("line").setAttribute("d", path);
      by("area").setAttribute("d", path + " V85 H0 Z");
    }
  }
  const ok = finished && !err && !s.failed,
    percent = ok ? 100 : total ? Math.min(99.9, (done * 100) / total) : 0;
  text("percent", percent.toFixed(1) + "%");
  by("bar").style.width = percent + "%";
  by("bar").parentElement.setAttribute("aria-valuenow",percent.toFixed(1));
  text(
    "speed",
    finished ? size(s.bytes / Math.max(0.001, elapsed)) + "/s" : stopping ? "—" : paused ? "Paused" : size(rate) + "/s",
  );
  text("amount", size(s.bytes) + " / " + size(s.total));
  text("verified", verify ? size(s.checked) : "—");
  text("count", s.success + s.failed + s.skipped + " / " + s.count);
  text(
    "eta",
    finished
      ? "in " + elapsed.toFixed(2) + " s"
      : rate > 0 && !paused && !stopping
        ? duration(Math.max(0, total - done) / rate) + " left"
        : "",
  );
  const title = finished
    ? err === "Stopped"
      ? "Transfer stopped"
      : err || s.failed
        ? "Needs attention"
        : s.skipped
          ? "Finished with skips"
          : mode === "test"
            ? (rechecking === "inspect" ? "Saved checksums match" : rechecking ? "Recheck complete" : "Test complete")
            : "Transfer complete"
    : stopping
      ? "Stopping…"
      : paused
        ? "Paused"
        : s.phase[1] || "Scanning";
  text("headline", title);
  // Keep changing per-file phases and throughput out of the live region.
  text("announcement", finished || stopping || paused ? title : "Transfer started");
  text(
    "phase",
    finished
      ? err || [s.success + " successful", s.skipped + " skipped", s.failed + " failed"].join("   ·   ")
      : s.phase[1] || "Preparing",
  );
  by("phase").classList.toggle("bad", !!err || !!s.failed);
  by("phase").title = by("phase").textContent;
  by("path").title = text(
    "path",
    finished && s.failed
      ? report.find((r) => r.status === "Failed")?.detail || "See file report"
      : clean(s.phase[0]),
  );
  text("summary", by("algorithm").value + "  ·  " + s.workers + (s.workers === 1 ? " worker" : " workers") + (s.reused ? "  ·  " + size(s.reused) + " reused" : ""));
  if (finished && report.length < s.size && report.length < Math.max(500, limit) && s.rows.length)
    poll();
  if (by("details").open && s.rows.length) details(false);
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
  if (by("chooser").open) by("chooser").close();
  pending = null;
  if (!valid) return toast("Clipboard or Explorer folder changed. Paste again.");
  if (finished) by("again").click();
  sources = p.paste;
  destination = p.dest;
  mode = p.cut ? "move" : "copy";
  by("conflict").value = policy;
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
function showConflicts(rows,moving) {
  text("duplicates", rows.length===1?"A file already exists":rows.length+" files already exist");
  const same = rows.some(r=>r.source===r.target);
  document.querySelector('[data-choice="replace"]').hidden=same || by("algorithm").value==="Off";
  text("collisionInfo","Choose for all listed files. Keep both adds a number to the incoming file. " +
    (same?"A file cannot replace itself.":by("algorithm").value==="Off"?"Replacement requires verification.":"Replace retains the old version beside the new one.")+
    (moving?" Verified moves keep a recovery copy. Skipped sources stay in place.":""));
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
    info.textContent="Existing "+size(r.existing)+" · Incoming "+size(r.incoming)+" from "+clean(r.source);
    card.append(name,info);
    list.append(card);
  }
  by("conflicts").showModal();
  list.scrollTop = 0;
}
window.receive = (v) => {
  if (v.confirmExit) {
    if (!by("confirm").open) confirmAction("Leave the queue?", queued.length + " waiting copies will leave the queue. No files will be changed.", () => send("exitQueue"));
  } else if (v.updates) updateSettings(v.updates);
  else if (v.init) {
    for (const name of [...v.init, "Off"]) by("algorithm").add(new Option(name, name));
    theme(v.theme);
    text(
      "cpu",
      "0 tunes concurrency to storage and workload across " +
        v.cores +
        " logical processors. Set a positive number to override.",
    );
    add(v.args);
  } else if (v.collisions) {
    if (stopping || !running) return send("resolve", {choice:"cancel"});
    showConflicts(v.collisions,v.moving);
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
      v.paste[0] + (v.paste.length > 1 ? " + " + (v.paste.length - 1) + " more" : "") + "\n→ " + v.dest,
    );
    text("choose", "Hikyaku · " + (v.cut ? "Move with recovery" : "Copy and verify"));
    icon(by("choose"), "shield");
    by("chooser").showModal();
  } else if (v.manifest) {
    if (mode==="test" && !running && !finished) setList(v.manifest);
  } else if (v.add) add(v.add);
  else if (v.dest) {
    if (running || finished) return;
    destination = v.dest;
    render();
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
      if (queued.length) toast("Queue held · " + queued.length + " waiting");
      drawQueue();
    }
    by("again").hidden = false;
    if ([document.body, by("pause"), by("cancel")].includes(document.activeElement)
        && !document.querySelector("dialog[open]")) by("again").focus();
    by("pause").hidden = by("cancel").hidden = true;
    poll();
  } else if (v.stats && (v.generation == null || v.generation === generation)) update(v.stats);
};
send("ready");

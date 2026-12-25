// The states of both windows that a person can see, with made-up files. Runs in Node (languages.cjs) and in a
// browser (layout.cjs). `w` is a fresh window of the page, `said` finds a text as the engine would send it.
function scenes(said) {
  const by = (w, id) => w.document.getElementById(id);
  const files = ["D:\\Fotos\\Sommer 2026\\IMG_0001.jpg", "D:\\Fotos\\Sommer 2026\\IMG_0002.jpg"];
  const stats = { phase: [files[0], said("Copying")], bytes: 3.1e9, total: 7.4e9, checked: 1.2e9, count: 1234, success: 611, skipped: 2, failed: 1, workers: 4, size: 3, reused: 0, work: [4.3e9, 14.8e9], silent: false, eased: false };
  const job = { sources: files, destination: "E:\\Sicherung", algorithm: "BLAKE3", workers: 0, conflict: "newer", mode: "copy" };
  const open = (w) => {
    w.receive({ init: ["BLAKE3", "SHA-256", "SHA-512", "MD5", "CRC32"], theme: w.look || "pine", add: [] });
    w.receive({ updates: { version: "1.0.1", automatic: true, reminders: true, latest: "1.2.0", newer: true, checked: 1766500000 } });
  };
  const chosen = (w, mode = "copy") => {
    open(w);
    w.document.querySelector(`[data-mode=${mode}]`).click();
    w.receive({ add: files });
    if (mode !== "test") w.receive({ dest: "E:\\Sicherung" });
  };
  const start = (w, mode) => {
    chosen(w, mode);
    by(w, "go").click();
    w.receive({ stats });
  };
  const report = (w) => {
    by(w, "report").click();
    const asked = w.sent.findLast((m) => m.cmd === "rows");
    const row = (status, detail) => ({ source: files[0], target: "E:\\Sicherung\\IMG_0001.jpg", status, detail, bytes: 4e6, hash: "" });
    w.receive({ rows: [row("Failed", said("The drive is full")), row("Skipped", said("A file with this name is already there")), row("Verified", ""), row("Moved", "")], offset: 0, more: true, request: asked?.request });
  };
  const jobs = [
    { id: "1766500000000000000-1.job", revision: "a", files: 5, completed: 2, job },
    { id: "1766400000000000000-1.job", revision: "b", files: 1, completed: 1, closed: true, checkable: 1, job: { ...job, mode: "move" } },
    { id: "3-1.job", problem: said("This record can't be read") },
  ];
  const history = (w) => {
    open(w);
    by(w, "recovery").click();
    w.receive({ jobs, older: "2-1.job", request: w.sent.at(-1).request });
  };
  const collisions = [1, 2].map((n) => ({ source: files[n - 1], target: "E:\\Sicherung\\IMG_000" + n + ".jpg", incoming: 4e6, existing: 3e6 }));
  const chosenAgain = (w) => { w.receive({ add: files }); w.receive({ dest: "E:\\Sicherung" }); };
  const window = {
    empty: open,
    copy: chosen,
    move: (w) => chosen(w, "move"),
    test: (w) => { chosen(w, "test"); w.receive({ manifest: "D:\\Fotos\\checksums.sha256" }); },
    selection: (w) => { chosen(w); by(w, "list").click(); },
    running: (w) => start(w),
    stalled: (w) => { start(w); w.receive({ stats: { ...stats, silent: true } }); },
    eased: (w) => { start(w); w.receive({ stats: { ...stats, eased: true } }); },
    small: (w) => { start(w); let now = 1e6; w.performance.now = () => now; for (let n = 0; n < 60; n++) { now += 200; w.receive({ stats: { ...stats, bytes: 3.1e9 + (n < 30 ? n * 1e8 : 3e9 + n * 1e5), success: 611 + Math.max(0, n - 30) * 400, count: 191234 } }); } },
    paused: (w) => { start(w); by(w, "pause").click(); w.receive({ stats }); },
    stop: (w) => { start(w); by(w, "cancel").click(); },
    failed: (w) => { start(w); w.receive({ done: true }); w.receive({ stats: { ...stats, reused: 4e8, problem: "IMG_0001.jpg: " + said("The drive is full") } }); },
    moved: (w) => { start(w, "move"); w.receive({ done: true }); w.receive({ stats: { ...stats, failed: 0, farewell: { gone: 611, kept: 2, why: said("Some changed after they were copied. They were kept.") } } }); },
    report: (w) => { start(w); w.receive({ done: true, exportable: true }); w.receive({ stats }); report(w); },
    explorer: (w) => { open(w); w.receive({ explorer: { way: "ask", menu: true } }); by(w, "gear").click(); },
    settings: (w) => { open(w); by(w, "gear").click(); by(w, "shell").value = "auto"; by(w, "shell").onchange({ target: by(w, "shell") }); },
    updates: (w) => { open(w); by(w, "gear").click(); by(w, "updatesOpen").click(); w.receive({ updates: { version: "1.0.1", latest: "1.2.0", newer: true, checked: 1766500000, storageError: said("Update settings are busy. Reopen this panel to retry.") } }); },
    licences: (w) => { open(w); w.receive({ licences: "0" }); },
    queue: (w) => { chosen(w); by(w, "enqueue").click(); chosenAgain(w); by(w, "enqueue").click(); by(w, "queueOpen").click(); },
    recovery: history,
    help: (w) => { history(w); w.document.querySelector("details").open = true; },
    resume: (w) => { history(w); w.document.querySelector("#joblist button").click(); },
    forget: (w) => { history(w); w.document.querySelectorAll("#joblist .item")[0].querySelectorAll("button")[1].click(); },
    recheck: (w) => { history(w); w.document.querySelectorAll("#joblist .item")[1].querySelector("button").click(); },
    paste: (w) => { open(w); w.receive({ paste: files, dest: "E:\\Sicherung", cut: true }); },
    delete: (w) => { chosen(w, "move"); by(w, "originals").value = "delete"; by(w, "originals").onchange?.({ target: by(w, "originals") }); by(w, "go").click(); },
    replace: (w) => { chosen(w); by(w, "conflict").value = "newer"; by(w, "conflict").onchange?.({ target: by(w, "conflict") }); by(w, "go").click(); },
    conflicts: (w) => { start(w, "move"); w.receive({ count: 12, collisions, moving: true }); },
    leftover: (w) => { history(w); w.receive({ leftover: "215-1.job", why: said("Some unfinished copies in {folder} couldn’t be removed. Another program may be using them.").replace("{folder}", "E:\\Sicherung") }); },
    toast: (w) => { open(w); by(w, "go").click(); w.receive({ warn: said("Something unexpected stopped the transfer. Finished files are complete. Open Recovery to go on.") }); },
  };
  const info = (w, more) => w.receive({ info: { version: "1.0.1", theme: w.look || "pine", fresh: true, ...more } });
  const setup = {
    install: (w) => info(w, {}),
    upgrade: (w) => info(w, { installed: "1.0.0", version: "1.0.1" }),
    working: (w) => { info(w, {}); by(w, "go").click(); },
    refused: (w) => { info(w, {}); by(w, "go").click(); w.receive({ done: true, error: said("Hikyaku is still open. Let its transfer finish or stop it, close the window, then try again.") }); },
    ready: (w) => { info(w, {}); by(w, "go").click(); w.finish({}); },
    warned: (w) => { info(w, {}); by(w, "go").click(); w.finish({ warn: said("Hikyaku is installed, but Windows refused a shortcut or its entry in the list of apps.") }); },
    remove: (w) => info(w, { removing: true, used: true, unfinished: 5 }),
    gone: (w) => { info(w, { removing: true, used: true }); by(w, "go").click(); w.finish({}); },
    stayed: (w) => { info(w, { removing: true, used: true }); by(w, "go").click(); w.finish({ left: { copies: ["E:\\Sicherung\\Fotos", "\\\\Server\\Sicherung"], history: "C:\\Users\\x\\AppData\\Local\\Hikyaku\\Jobs", settings: true, engine: "C:\\Users\\x\\AppData\\Local\\Hikyaku\\WebView2" } }); },
  };
  return { window, setup };
}
if (typeof module !== "undefined") module.exports = scenes;

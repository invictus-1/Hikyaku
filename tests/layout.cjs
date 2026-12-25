// Whether every text has its room, in every language, in every look, and with texts 40 % longer than English.
// Needs only the unseen browser of the page tests: node tests/layout.cjs [folder for pictures [language ...]]
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { pathToFileURL } = require("node:url");
const { build, table, bracketed, say, LANGUAGES } = require("./languages.cjs");
// HIKYAKU_BROWSER: another Chromium, where this one is missing.
const home = process.env.HIKYAKU_BROWSER || path.join(__dirname, "../local/test-browsers/chromium_headless_shell-1148/chrome-win/headless_shell.exe");
const work = fs.mkdtempSync(path.join(os.tmpdir(), "hikyaku-layout-"));
process.on("exit", () => { try { fs.rmSync(work, { recursive: true, force: true, maxRetries: 5 }); } catch {} });
const list = fs.readFileSync(path.join(__dirname, "scenes.js"), "utf8");
const SIZES = { window: [[774, 584], [650, 530]], setup: [[820, 520]] };
const THEMES = ["pine", "dusk", "snow", "sakura", "umi", "momiji", "sumi"];

/** Runs in the page: what is cut off, on two lines or on top of something else. */
function faults(w) {
  const d = w.document, out = [];
  const open = [...d.querySelectorAll("dialog[open]")].at(-1);
  const seen = (el) => el.checkVisibility() && el.getClientRects().length && (!open || open.contains(el));
  const name = (el) => (el.id ? "#" + el.id : el.tagName.toLowerCase() + (el.dataset.theme || el.dataset.mode || "")) + " “" + el.textContent.trim().slice(0, 50) + "”";
  const box = (el) => { const r = d.createRange(); r.selectNodeContents(el); return r.getBoundingClientRect(); };
  const things = [...d.querySelectorAll("button,select,label,h1,h2,h3,p,b,small,summary,strong,span,.sub,.metrics>div,input")].filter((el) => seen(el) && !el.closest("svg,.sr,option"));
  for (const el of things) {
    const css = w.getComputedStyle(el), r = el.getBoundingClientRect();
    // Places of files are cut on purpose, with dots.
    const file = /:\\/.test(el.textContent);
    if (el.scrollWidth > el.clientWidth + 1 && css.overflowX !== "visible" && css.display !== "inline" && !file) out.push("cut off: " + name(el) + " " + el.scrollWidth + " > " + el.clientWidth);
    if (el.tagName === "BUTTON" && el.textContent.trim()) {
      const t = box(el);
      if (t.width > r.width + 1) out.push("too wide: " + name(el));
      const lines = new Set([...el.childNodes].filter((n) => n.nodeType === 3 && n.nodeValue.trim()).flatMap((n) => { const x = d.createRange(); x.selectNodeContents(n); return [...x.getClientRects()].map((q) => Math.round(q.top)); }));
      if (lines.size > 1) out.push("two lines: " + name(el));
    }
    if (el.tagName === "SELECT") {
      const pen = (w.pen ??= d.createElement("canvas").getContext("2d"));
      pen.font = css.font;
      const room = el.clientWidth - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight) - 20; // the arrow
      // The two longest choices, made longer still, show their end only in the open list.
      for (const o of el.options) if (pen.measureText(o.text).width > room + 1) (w.longer && o.text.length > 40) || out.push("cut off in the list: " + name(el).split(" ")[0] + " “" + o.text + "” " + Math.round(pen.measureText(o.text).width) + " > " + Math.round(room));
    }
    if (!el.closest("#items,#joblist,#duplicatesList,#queueRows,dialog") && (r.right > w.innerWidth + 1 || r.bottom > w.innerHeight + 1)) out.push("outside: " + name(el));
  }
  // Neighbours that lie on each other, only the part of them that isn't scrolled away.
  const shown = (el) => {
    let { left, right, top, bottom } = el.getBoundingClientRect();
    for (let p = el.parentElement; p && p !== d.body; p = p.parentElement)
      if (/auto|scroll|hidden/.test(w.getComputedStyle(p).overflowY)) {
        const r = p.getBoundingClientRect();
        [left, right, top, bottom] = [Math.max(left, r.left), Math.min(right, r.right), Math.max(top, r.top), Math.min(bottom, r.bottom)];
      }
    return { left, right, top, bottom };
  };
  const alone = things.filter((el) => ["BUTTON", "SELECT", "INPUT", "B", "P", "H1", "H2", "H3", "STRONG", "SPAN"].includes(el.tagName) && !el.closest("#toast"));
  for (let i = 0; i < alone.length; i++)
    for (let k = i + 1; k < alone.length; k++) {
      const a = alone[i], b = alone[k];
      if (a.contains(b) || b.contains(a) || !a.textContent.trim() || !b.textContent.trim()) continue;
      const x = shown(a), y = shown(b);
      if (Math.min(x.right, y.right) - Math.max(x.left, y.left) > 2 && Math.min(x.bottom, y.bottom) - Math.max(x.top, y.top) > 3) out.push("on each other: " + name(a) + " and " + name(b));
    }
  for (const el of [d.documentElement, open].filter(Boolean)) if (el.scrollWidth > el.clientWidth + 1) out.push("sideways: " + (el.id || "page"));
  if (w.strict && open && open.scrollHeight > open.clientHeight + 1) out.push("has to be scrolled: " + open.id);
  if (open && open.getBoundingClientRect().height > w.innerHeight) out.push("too high: " + open.id);
  return out;
}
const before = "window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.matchMedia=q=>({matches:/reduce/.test(q)});";
function browser(file, ...more) {
  const url = pathToFileURL(file).href;
  return execFileSync(home, ["--no-sandbox", "--disable-gpu", "--hide-scrollbars", "--force-prefers-reduced-motion", "--user-data-dir=" + path.join(work, "profile"), ...more, url], { timeout: 120000, maxBuffer: 1 << 28, windowsHide: true, stdio: ["ignore", "pipe", "ignore"] }).toString("utf8");
}
/** One page that shows every state of a window in a frame, one after the other, and writes down what is wrong. */
function measure(names, themes) {
  const tables = Object.fromEntries(names.map((l) => [l, l === "long" ? bracketed(0.4) : table(l)]));
  const jobs = names.flatMap((l) => ["window", "setup"].map((part) => [l, part, build(part, tables[l], before)]));
  const safe = (x) => JSON.stringify(x).replaceAll("<", "\\u003c");
  const file = path.join(work, "all.html");
  fs.writeFileSync(file, `<!doctype html><meta charset=UTF-8><body><pre id=out></pre><script>${list}
const faults=${faults};const jobs=${safe(jobs)},tables=${safe(tables)},sizes=${safe(SIZES)},themes=${safe(themes)};
(async()=>{const found=[];let count=0;
for(const [l,part,html] of jobs)for(const size of sizes[part]){
 const all=scenes(k=>tables[l].table[k]??k)[part];
 for(const name of Object.keys(all))for(const look of (size===sizes[part][0]?themes:[themes[0]])){
  const f=document.createElement("iframe");f.style.cssText="position:absolute;border:0;left:0;top:0;width:"+size[0]+"px;height:"+size[1]+"px";f.srcdoc=html;
  await new Promise(go=>{f.onload=go;document.body.append(f)});
  const w=f.contentWindow;w.look=look;w.longer=l==="long";
  try{all[name](w);for(const x of faults(w))found.push([l,part+" "+name,size.join("×"),look,x].join(" | "));}catch(e){found.push([l,name,"ERROR "+e.stack].join(" | "))}
  count++;f.remove();
 }}
document.getElementById("out").textContent="DONE "+count+"\\n"+found.join("\\n");document.title="done";
})();</script>`);
  const text = browser(file, "--dump-dom", "--virtual-time-budget=600000", "--window-size=900,700");
  const out = /<pre id="out">([^]*?)<\/pre>/.exec(text)?.[1] ?? "";
  if (!out.startsWith("DONE")) throw new Error("the browser didn't come to its end");
  const [first, ...found] = out.replaceAll("&gt;", ">").replaceAll("&amp;", "&").replaceAll("&nbsp;", " ").split("\n").filter(Boolean);
  return { count: +first.split(" ")[1], found };
}
function picture(folder, l, part, name, look = "pine") {
  const file = path.join(work, "one.html"), [x, y] = SIZES[part][0], words = l === "long" ? bracketed(0.4) : table(l);
  const run = `<script>${list}\nwindow.look=${JSON.stringify(look)};scenes(k=>(${JSON.stringify(words.table).replaceAll("<", "\\u003c")})[k]??k)[${JSON.stringify(part)}][${JSON.stringify(name)}](window)</script></body>`;
  fs.writeFileSync(file, build(part, words, before).replace("</body>", () => run));
  const target = path.join(folder, `Hikyaku ${l} ${part === "setup" ? "setup " : ""}${name}${look === "pine" ? "" : " " + look}.png`);
  browser(file, "--screenshot=" + target, `--window-size=${x},${y}`, "--virtual-time-budget=1500");
  return target;
}
module.exports = { measure, picture, THEMES };
if (require.main === module) {
  const [folder, ...names] = process.argv.slice(2);
  if (folder) for (const l of names) for (const [part, pages] of [["window", ["copy", "running", "small", "stalled", "failed", "settings", "updates", "recovery", "conflicts", "delete"]], ["setup", ["install", "remove"]]]) for (const name of pages) picture(folder, l, part, name);
  else {
    const { count, found } = measure([...LANGUAGES, "long"], ["pine"]);
    console.log(found.join("\n"));
    console.log(count + " pages, " + found.length + " faults");
    process.exitCode = found.length ? 1 : 0;
  }
}

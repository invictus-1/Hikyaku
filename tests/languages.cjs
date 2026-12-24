// Both windows in every language. Run with Node + jsdom, after window.cjs or by itself.
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const scenes = require("./scenes.js");
const root = path.join(__dirname, "..");
const read = (p) => fs.readFileSync(path.join(root, p), "utf8");
const LANGUAGES = ["en", "de", "es", "ru", "zh", "ja", "ko"];
const file = (l) => JSON.parse(read("lang/" + l + ".json"));
const en = file("en");
const table = (l) => ({ lang: l, table: l === "en" ? {} : file(l), en });
/** A language nobody speaks: every text stands in brackets, so what misses the table shows. `longer` adds to it. */
function bracketed(longer = 0) {
  const own = {};
  const more = (s) => " abcdefg hij".repeat(40).slice(0, Math.ceil(s.replace(/\{\w+\}/g, "").length * longer)).trimEnd();
  const one = (s) => "⟦" + s + more(s) + "⟧";
  for (const [key, value] of Object.entries(file("de"))) own[key] = Array.isArray(value) ? en[key].map(one) : one(key.split("||")[0]);
  return { lang: "de", table: own, en };
}
/** The page as the program puts it together. */
function build(part, words, before = "") {
  const ui = part === "window";
  const fill = {
    CSS: read("ui/themes.css") + read(ui ? "ui/app.css" : "setup/setup.css"),
    SCENE: ui ? read("assets/scene.svg") : "",
    SCRIPT: before + read("ui/words.js") + read(ui ? "ui/app.js" : "setup/setup.js"),
    WORDS: JSON.stringify(words).replaceAll("<", "\\u003c"),
  };
  return Object.entries(fill).reduce((s, [k, v]) => s.replace("@" + k + "@", () => v), read(ui ? "ui/index.html" : "setup/index.html"));
}
const say = (words) => (key) => words.table[key] ?? key;
module.exports = { build, table, bracketed, say, LANGUAGES };

async function run() {
  const { JSDOM } = require("jsdom");
  const nothing = new Proxy(() => {}, { get: (_, k) => (k === Symbol.toPrimitive ? () => 0 : nothing), apply: () => nothing, set: () => true });
  function launch(part, words) {
    const sent = [];
    return new JSDOM(build(part, words).replace(/<style>.*<\/style>/s, ""), {
      runScripts: "dangerously",
      beforeParse(w) {
        w.ipc = { postMessage: (s) => sent.push(JSON.parse(s)) };
        w.sent = sent;
        w.matchMedia = () => ({ matches: true });
        w.HTMLCanvasElement.prototype.getContext = () => nothing;
        w.HTMLDialogElement.prototype.showModal ??= function () { this.open = true; };
        w.HTMLDialogElement.prototype.close ??= function () { this.open = false; };
      },
    }).window;
  }
  // A closed window gives its memory back only when Node comes to rest.
  const closed = (w) => (w.close(), new Promise((go) => setImmediate(go)));
  /** Every text a person could meet, with where it stands. */
  function texts(w) {
    const out = [], all = w.document.createTreeWalker(w.document.body, w.NodeFilter.SHOW_TEXT);
    while (all.nextNode()) {
      const s = all.currentNode.nodeValue, el = all.currentNode.parentElement;
      if (/\p{L}/u.test(s) && !el.closest("[translate=no],script,style,svg,time")) out.push([el.id || el.tagName, s]);
    }
    for (const el of w.document.body.querySelectorAll("*"))
      for (const name of ["title", "placeholder", "aria-label", "label"])
        if (/\p{L}/u.test(el.getAttribute(name) || "") && !el.closest("[translate=no],svg")) out.push([el.id || el.tagName, el.getAttribute(name)]);
    return out;
  }
  // What stays as it is: files, places, methods of checking, the name.
  const kept = [/[DE]:\\[^\n→⟧]*/g, /IMG_\d+\.jpg/g, /checksums\.sha256/g, /BLAKE3|SHA-\d+|MD5|CRC32|\d+-\d+\.job|Hikyaku/g];
  const outside = (s) => {
    for (let before = ""; before !== s; ) [before, s] = [s, s.replace(/⟦[^⟦⟧]*⟧/g, "")];
    return kept.reduce((r, x) => r.replace(x, ""), s);
  };
  {
    const words = bracketed(), all = scenes(say(words));
    let seen = 0;
    for (const part of ["window", "setup"])
      for (const [name, show] of Object.entries(all[part])) {
        const w = launch(part, words);
        show(w);
        for (const [where, s] of texts(w)) {
          assert.ok(!/\p{L}/u.test(outside(s)), `${part}, ${name}, ${where} still says ${JSON.stringify(outside(s))} in ${JSON.stringify(s)}`);
          seen++;
        }
        await closed(w);
      }
    assert.ok(seen > 2000, "only " + seen + " texts");
    console.log("ok   nothing is left in English, " + seen + " texts");
  }
  for (const l of LANGUAGES) {
    const words = table(l), all = scenes(say(words));
    for (const part of ["window", "setup"])
      for (const [name, show] of Object.entries(all[part])) {
        const w = launch(part, words);
        show(w);
        assert.equal(w.document.documentElement.lang, l);
        for (const [where, s] of texts(w)) assert.ok(!/\{\w+\}|undefined|\|\||NaN|\[object/.test(s), `${l}, ${name}, ${where}: ${s}`);
        await closed(w);
      }
    console.log("ok   both windows in " + l);
  }
  {
    // Another language is there at once, also in what was said before, and English comes back as it was.
    const w = launch("window", table("en")), by = (id) => w.document.getElementById(id);
    scenes((s) => s).window.settings(w);
    assert.equal(by("language").value, "");
    const before = texts(w);
    for (const l of LANGUAGES.slice(1)) {
      by("language").value = l;
      by("language").onchange();
      assert.deepEqual(w.sent.at(-1), { cmd: "language", language: l });
      w.receive({ words: table(l) });
      const own = table(l).table;
      assert.equal(by("settingsTitle").textContent, own["Settings"]);
      assert.equal(by("headline").textContent, own["New transfer"]);
      assert.equal(by("go").textContent.trim(), own["Start copy"]);
      assert.equal(by("gear").getAttribute("aria-label"), own["Settings"]);
      assert.equal(by("noCheck").textContent, own["Off · don’t check the copies"]);
      assert.equal(by("shellHelp").textContent, own["Copies and cuts start automatically. After a move, the originals go to the Recycle Bin. You choose what happens to existing files. Resets on exit."]);
      assert.equal(by("language").value, l);
    }
    w.receive({ words: table("en") });
    assert.deepEqual(texts(w), before);
    w.close();
    console.log("ok   the language changes at once");
  }
  {
    // The kept choice is shown. What the program doesn't know counts as Windows' own.
    for (const [saved, shown] of [["ja", "ja"], ["", ""], ["xx", ""], [undefined, ""]]) {
      const w = launch("window", table("ja"));
      w.receive({ init: ["BLAKE3"], language: saved });
      assert.equal(w.document.getElementById("language").value, shown);
      w.close();
    }
    console.log("ok   the choice is kept");
  }
  {
    // While files are copied, and in the queue.
    const w = launch("window", table("en")), by = (id) => w.document.getElementById(id);
    scenes((s) => s).window.paused(w);
    w.receive({ words: table("de") });
    assert.equal(by("headline").textContent, "Pausiert");
    assert.equal(by("pause").textContent.trim(), "Fortsetzen");
    assert.match(by("amount").textContent, /^2,9 GiB/);
    w.close();
    const q = launch("window", table("en"));
    scenes((s) => s).window.queue(q);
    q.receive({ words: table("ru") });
    assert.match(q.document.getElementById("queueOpen").textContent, /Очередь · 2/);
    assert.match(q.document.getElementById("queueRows").textContent, /Убрать/);
    q.close();
    console.log("ok   the language changes during a copy");
  }
}
module.exports.run = run;
if (require.main === module) run();

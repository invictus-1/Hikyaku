const by = (id) => document.getElementById(id);
const send = (cmd, data = {}) => window.ipc.postMessage(JSON.stringify({ cmd, ...data }));
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const smooth = (x) => ((x = clamp(x)), x * x * (3 - 2 * x));
const mix = (a, b, k) => a + (b - a) * k;
const NS = "http://www.w3.org/2000/svg";
function add(parent, name, attributes = {}, style = "") {
  const el = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attributes)) el.setAttribute(k, v);
  if (style) el.style.cssText = style;
  parent.append(el);
  return el;
}
/* The same picture every time. */
let seed = 11;
const random = (a = 0, b = 1) => ((seed = (seed * 16807) % 2147483647), a + ((b - a) * (seed - 1)) / 2147483646);

// ---- What the page shows ----
let look = "pine", removing = false, stage = "ask", shown = 0, wanted = 0;
const LOOKS = [["pine", t("Pine")], ["dusk", t("Dusk")], ["snow", t("Snow")], ["sakura", t("Sakura")], ["umi", t("Umi")], ["momiji", t("Momiji")], ["sumi", t("Sumi")]];
for (const [id, name] of LOOKS) {
  const b = document.createElement("button");
  b.dataset.theme = id;
  b.title = name;
  b.setAttribute("aria-label", name);
  b.onclick = () => paint(id);
  by("looks").append(b);
}
function paint(id) {
  if (!LOOKS.some(([k]) => k === id)) id = "pine";
  look = document.body.className = id;
  for (const b of by("looks").children) b.setAttribute("aria-pressed", b.dataset.theme === id);
  fillAir();
}
function say(title, lead, bad = false) {
  by("title").textContent = title;
  by("lead").textContent = lead;
  by("lead").classList.toggle("bad", bad);
}
function buttons(go, other) {
  by("go").textContent = go || "";
  by("go").hidden = !go;
  by("other").textContent = other || "";
  by("other").hidden = !other;
  (go ? by("go") : by("other")).focus({ focusVisible: false });
}
window.receive = (v) => {
  if (v.info) {
    const i = v.info;
    removing = i.removing;
    paint(i.theme);
    by("desktop").checked = i.fresh || i.desktop;
    by("explorer").checked = !!i.explorer;
    by("deskRow").hidden = by("askRow").hidden = by("looks").hidden = removing;
    by("allRow").hidden = !removing || !(i.used || i.theme);
    if (removing) {
      document.title = t("Remove Hikyaku");
      by("unfinished").textContent = !i.unfinished ? "" : tn("{n} interrupted transfers can’t be resumed then. Their unfinished copies are removed.", i.unfinished);
      say(t("Remove Hikyaku?"), t("The program goes. Your files stay as they are, copies and originals."));
      buttons(t("Remove||button: uninstall the program"), t("Cancel"));
      by("note").textContent = "";
    } else {
      say("Hikyaku", t("Copies and moves files in parallel, and reads every copy back to prove that it is right."));
      buttons(i.installed ? t("Update to {version}", { version: i.version }) : t("Install"), "");
      by("note").textContent = i.installed ? t("Version {version} is installed. Your settings and history stay.", { version: i.installed })
        : t("Version {version} · Only for your Windows account, no administrator needed.", { version: i.version });
    }
  } else if ("progress" in v) wanted = v.progress;
  else if (v.done) end(v);
};
let result = null;
function begin() {
  stage = "work";
  shown = wanted = 0;
  result = null;
  by("options").hidden = true;
  by("track").hidden = false;
  by("note").textContent = "";
  say(removing ? t("Removing Hikyaku") : t("Installing Hikyaku"), removing ? t("Taking the program off this PC.") : t("Writing the program and reading it back."));
  buttons("", "");
  send("work", { desktop: by("desktop").checked, explorer: by("explorer").checked, everything: by("everything").checked, theme: look });
}
function end(v) {
  if (still || v.error) finish(v);
  else {
    result = v;
    wanted = 1;
  }
}
/** What a removal had to leave behind, each by its own name. Nothing: "". */
function stayed(left) {
  return [
    left?.copies?.length && t("Unfinished copies, ending in “-partial”, couldn’t be removed. If there are any, they are in {folders}", { folders: left.copies.join(", ") }),
    left?.history && t("Some of its history couldn’t be removed. It is in {folder}", { folder: left.history }),
    left?.settings && t("Its settings couldn’t be removed from Windows’ registry."),
    left?.engine && t("A folder of its window couldn’t be removed. Nothing of yours is in it: {folder}", { folder: left.engine }),
  ].filter(Boolean).join("\n");
}
function finish(v) {
  result = null;
  by("track").hidden = true;
  if (v.error) {
    stage = "ask";
    shown = wanted = 0;
    say(removing ? t("Not removed") : t("Not installed"), v.error, true);
    buttons(t("Try again"), t("Close"));
    return;
  }
  stage = "done";
  delivered = now;
  if (removing) {
    say(t("Hikyaku is gone"), stayed(v.left) || t("Thank you for trying it. Take care of your files."));
    buttons(t("Close"), "");
  } else {
    say(t("Delivered"), v.warn || t("Hikyaku is ready. You find it in the Start menu."));
    buttons(t("Open Hikyaku"), t("Close"));
  }
}
by("go").onclick = () => {
  if (stage === "ask") begin();
  else if (stage === "done") send(removing ? "close" : "open");
};
by("other").onclick = by("close").onclick = () => stage !== "work" && send("close");
by("min").onclick = () => send("min");
document.querySelector(".bar").onmousedown = (e) => !e.target.closest("button") && e.button === 0 && send("drag");
document.onkeydown = (e) => e.key === "Escape" && stage !== "work" && send("close");

// ---- The scene ----
const W = 820;
for (let i = 0; i < 46; i++)
  add(by("stars"), "circle", { cx: random(250, W), cy: random(8, 250), r: random(0.5, 1.5) }).dataset.at = random(0, 6);
for (let i = 0; i < 9; i++) {
  const y = random(60, 270), x = random(0, W), w = random(50, 150);
  const g = add(by("clouds"), "path", { d: `M${x} ${y}h${w}M${x + 18} ${y + 7}h${w * 0.6}` });
  g.dataset.v = random(3, 9);
}
/* A range that ends as it begins, so that it can go by for ever. */
function range(base, height, steps, sharp) {
  const waves = [1, 2, 3, 5].map((n) => [n, random(0, 6.28), random(0.4, 1) / n]);
  const at = (x) => {
    let h = 0;
    for (const [n, p, a] of waves) h += a * (sharp ? 1 - 2 * Math.abs(((((x / W) * n + p) % 1) + 1) % 1 - 0.5) * 2 : Math.sin((x / W) * n * 6.2832 + p));
    return base - h * height;
  };
  let d = `M0 540`;
  for (let i = 0; i <= steps * 2; i++) d += `L${((i * W) / steps).toFixed(1)} ${at((i * W) / steps).toFixed(1)}`;
  return [d + `V540Z`, at];
}
const layers = [];
[["m1", 372, 34, 41, true, 7], ["m2", 404, 28, 34, true, 14], ["m3", 442, 18, 60, false, 28], ["m4", 482, 11, 60, false, 58]].forEach(([colour, base, height, steps, sharp, speed], n) => {
  const g = add(by("land"), "g", {}, `fill:var(--${colour})`);
  const [d, at] = range(base, height, steps, sharp);
  add(g, "path", { d });
  if (n > 1)
    for (let i = 0; i < (n === 2 ? 16 : 13); i++) {
      const x = random(0, W), k = n === 2 ? random(0.7, 1.1) : random(1.5, 2.6);
      for (const shift of [0, W])
        add(g, "path", { d: "M0-26-4-17l2-1-4 7 3-1-5 8 4-1-6 8h20l-6-8 4 1-5-8 3 1-4-7 2 1Z", transform: `translate(${x + shift} ${at(x) + 3}) scale(${k})` });
    }
  layers.push({ g, speed });
});
const breezes = Array.from({ length: 7 }, () => ({ el: add(by("wind"), "path"), x: random(300, W + 300), y: random(120, 380), w: random(40, 130), v: random(160, 330) }));

// ---- The crane: a sheet of paper that folds itself ----
// Each part: colour, points when folded, the same points on the flat sheet.
const PARTS = [
  ["wing4", [[58, 54], [87, 25], [80, 57], [48, 77]], [[50, 50], [100, 0], [100, 50], [100, 100]]],
  ["wing3", [[12, 78], [56, 53], [89, 44], [111, 32], [92, 51], [58, 64]], [[0, 100], [50, 50], [75, 75], [100, 100], [66, 100], [33, 100]]],
  ["wing5", [[18, 90], [57, 56], [90, 47], [58, 64]], [[20, 100], [50, 72], [80, 100], [50, 100]]],
  ["wing2", [[66, 55], [0, 7], [37, 17], [84, 48]], [[50, 50], [0, 0], [50, 0], [100, 0]]],
  ["wing4", [[0, 7], [66, 55], [42, 46]], [[0, 0], [50, 50], [0, 100]]],
  ["wing1", [[64, 56], [101, 32], [111, 32], [93, 45], [85, 53]], [[50, 50], [68, 42], [72, 50], [66, 58], [58, 56]]],
  ["beak", [[111, 32], [108, 36], [124, 31]], [[72, 50], [71, 51], [73, 50]]],
];
const crane = by("crane");
const string = add(crane, "path", { "stroke-width": 0.8 }, "stroke:var(--wing2);fill:none");
const letter = add(crane, "g");
add(letter, "rect", { x: -13, y: 0, width: 26, height: 17, rx: 1.5 }, "fill:#fffaf0");
const back = add(letter, "path", { d: "M-13 .5 0 9.5 13 .5" }, "fill:none;stroke:#b9a58a;stroke-width:1");
const seal = add(letter, "circle", { cx: 0, cy: 9, r: 3.2 }, "fill:#d2493a");
const tick = add(letter, "path", { d: "M-6 8.5-1.5 13 7 3.5", pathLength: 1, "stroke-dasharray": 1, "stroke-dashoffset": 1, "stroke-linecap": "round", "stroke-linejoin": "round" }, "fill:none;stroke:#1f8a6d;stroke-width:2.6");
const body = add(crane, "g");
const parts = PARTS.map(([colour, folded, flat]) => ({
  folded, flat,
  el: add(body, "polygon", { "stroke-width": 0.5, "stroke-linejoin": "round" }, `fill:var(--${colour});stroke:var(--${colour})`),
  sheet: add(body, "polygon", { "stroke-width": 0.5 }, "fill:#fffdf8;stroke:#e5dccb"),
}));
/* A wing turns about where it meets the body. */
function turn([x, y], [cx, cy], angle) {
  const c = Math.cos(angle), s = Math.sin(angle);
  return [cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c];
}
function pose(fold, beat) {
  const flap = Math.sin(beat);
  parts.forEach((p, n) => {
    const k = smooth(fold * 2.1 - n * 0.17);
    const points = p.folded.map((q, i) => {
      if ((n === 3 && (i === 1 || i === 2)) || (n === 4 && i === 0)) q = turn(q, [70, 53], -0.36 * flap - 0.1);
      if (n === 0 && i === 1) q = turn(q, [60, 56], 0.4 * flap);
      return [mix(p.flat[i][0], q[0], k), mix(p.flat[i][1], q[1], k)].map((v) => v.toFixed(2)).join();
    }).join(" ");
    p.el.setAttribute("points", points);
    p.sheet.setAttribute("points", points);
    p.sheet.style.opacity = 1 - k;
  });
}

// ---- What is in the air: petals, leaves, snow, spray ----
const air = by("air"), pen = air.getContext("2d");
let bits = [];
function fillAir() {
  const kind = { snow: 70, sakura: 34, momiji: 22, umi: 26, pine: 14, dusk: 18, sumi: 10 }[look];
  bits = Array.from({ length: kind }, () => ({ x: Math.random() * W, y: Math.random() * 520, s: 0.6 + Math.random(), r: Math.random() * 6.3, v: 0.5 + Math.random() }));
}
function drawAir(dt, speed) {
  const ratio = devicePixelRatio || 1, w = air.clientWidth, h = air.clientHeight;
  if (air.width !== Math.round(w * ratio)) {
    air.width = Math.round(w * ratio);
    air.height = Math.round(h * ratio);
  }
  pen.setTransform((ratio * w) / W, 0, 0, (ratio * h) / 520, 0, 0);
  pen.clearRect(0, 0, W, 520);
  const css = getComputedStyle(document.body), colour = css.getPropertyValue(["umi", "pine", "dusk", "sumi"].includes(look) ? "--sun1" : "--bloom");
  pen.fillStyle = colour;
  for (const b of bits) {
    const fall = { snow: 34, sakura: 26, momiji: 38 }[look] || 4;
    b.x -= (12 + speed * 0.5) * b.v * dt;
    b.y += fall * b.v * dt + Math.sin(now * 1.3 + b.r) * 0.25;
    b.r += dt * (look === "momiji" ? 1.6 : 0.9) * b.v;
    if (b.x < -20) b.x = W + 15;
    if (b.y > 530) b.y = -10;
    pen.save();
    pen.translate(b.x, b.y);
    // Not over the text.
    pen.globalAlpha = clamp((b.x - 330) / 120) * (look === "pine" || look === "dusk" || look === "sumi" || look === "umi" ? 0.35 + 0.35 * Math.sin(now * 2 + b.r) : 0.9);
    pen.scale(b.s, b.s);
    pen.rotate(b.r);
    pen.beginPath();
    if (look === "sakura") {
      pen.scale(1, 0.5 + 0.5 * Math.abs(Math.sin(b.r * 1.3)));
      pen.moveTo(0, 0);
      pen.quadraticCurveTo(4, -7, 11, -4);
      pen.lineTo(9.5, -2.5);
      pen.lineTo(12, -1.5);
      pen.quadraticCurveTo(8, 5, 0, 0);
    } else if (look === "momiji") {
      for (let i = 0; i < 14; i++) {
        const a = (i / 14) * 6.2832 - 1.57, r = i % 2 ? 3.4 : [10, 8.5, 7.5, 5, 7.5, 8.5, 9][i / 2];
        pen.lineTo(Math.cos(a) * r, Math.sin(a) * r);
      }
    } else pen.arc(0, 0, look === "snow" ? 1.9 : 1.2, 0, 6.3);
    pen.fill();
    pen.restore();
  }
}

// ---- One picture after the other ----
let now = 0, before = 0, way = 0, beat = 0, delivered = 0, speed = 14, dawn = 0;
function frame(ms) {
  const dt = Math.min(0.05, (ms - before) / 1000);
  before = ms;
  now += dt;
  // A steady climb, also when the work is done in a blink.
  if (stage === "work") {
    shown = Math.min(result ? 1 : 0.96, wanted, shown + dt / 2.6);
    by("fill").style.width = shown * 100 + "%";
    by("track").setAttribute("aria-valuenow", Math.round(shown * 100));
    if (result && shown >= 1) finish(result);
  }
  const working = stage === "work", since = stage === "done" ? now - delivered : 0;
  speed = mix(speed, working ? 90 : 14, 1 - Math.exp(-dt * 1.6));
  way += speed * dt;
  // Installing brings the day, removing ends it.
  const goal = stage === "done" ? 1 : working ? shown : 0;
  dawn = mix(dawn, goal, 1 - Math.exp(-dt * 2.5));
  const day = removing ? 1 - dawn : 0.3 + dawn * 0.7;
  by("sun").setAttribute("transform", `translate(0 ${mix(455, 170, smooth(day))})`);
  by("night").style.opacity = (1 - day) * 0.62;
  by("stars").style.opacity = clamp(1.15 - day * 1.1);
  for (const s of by("stars").children) s.style.opacity = 0.55 + 0.45 * Math.sin(now * 1.7 + +s.dataset.at);
  for (const c of by("clouds").children) c.setAttribute("transform", `translate(${((((-now * c.dataset.v - way * 0.06) % 1100) + 1100) % 1100) - 180} 0)`);
  layers.forEach((l) => l.g.setAttribute("transform", `translate(${-((way * l.speed) / 40) % W} 0)`));
  for (const b of breezes) {
    b.x -= b.v * dt * (0.4 + speed / 60);
    if (b.x < -b.w) b.x = W + random(0, 200);
    b.el.setAttribute("d", `M${b.x} ${b.y}q${b.w / 2} -5 ${b.w} 0`);
  }
  // First a sheet, then a crane, then away with it.
  const fold = clamp((now - 0.5) / 1.5), lift = smooth((now - 1.5) / 1.2);
  beat += dt * (working ? 9 : 4.2) * lift;
  pose(fold, lift ? beat : 0);
  let x = 505 + Math.sin(now * 0.5) * 9 * lift, y = 190 + Math.sin(beat - 0.9) * -5 * lift + Math.sin(now * 0.8) * 6 * lift, tilt = Math.sin(now * 0.8) * 2 * lift + (1 - lift) * 8;
  if (working) tilt -= 3;
  if (removing && stage === "done") {
    x += 190 * since ** 1.6;
    y -= 46 * since ** 1.6;
    tilt -= 8 * smooth(since);
  }
  crane.setAttribute("transform", `translate(${x} ${y}) rotate(${tilt} 90 80) scale(1.55)`);
  // The letter hangs below. At the end it is set down and opens.
  const swing = Math.sin(now * 2.1) * (working ? 9 : 5) - (working ? 9 : 0), down = removing ? 0 : smooth(since / 1.1), open = removing ? 0 : smooth((since - 1) / 0.6);
  const bob = Math.sin(now * 1.4) * 2 * down;
  const lx = mix(52 + Math.sin((-swing * Math.PI) / 180) * 22, 74, down), ly = mix(96, 122 + bob, down);
  string.setAttribute("d", `M56 62L${lx} ${ly}`);
  string.style.opacity = smooth((now - 1.7) / 0.4) * (1 - smooth(since * 4)) + (removing ? smooth(since * 4) : 0);
  letter.style.opacity = smooth((now - 1.7) / 0.4);
  letter.setAttribute("transform", `translate(${lx} ${ly}) rotate(${swing * (1 - down)}) scale(${1 + down * 1.3})`);
  back.style.opacity = seal.style.opacity = 1 - open;
  tick.setAttribute("stroke-dashoffset", 1 - smooth((since - 1.3) / 0.5));
  drawAir(dt, speed);
  if (!still) requestAnimationFrame(frame);
}
paint("pine");
if (still) {
  now = 9;
  before = -50;
  frame(0);
  // Without movement, but the picture still follows what happens.
  setInterval(() => frame(before + 50), 1000);
} else requestAnimationFrame((ms) => ((before = ms), frame(ms)));
send("ready");

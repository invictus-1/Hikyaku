"use strict";
// The words, in the chosen language. The English text is the key. The program puts the table into the page
// (lang/). What isn't in it stays English, and what follows || is only a hint for translators.
let words, lang, place;
const formOf = {
  ru: (n) => (n % 10 === 1 && n % 100 !== 11 ? 0 : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? 1 : 2),
  zh: () => 0,
  ja: () => 0,
  ko: () => 0,
};
const formats = new Map();
/** A number as the language writes it, with so many digits behind the comma. */
function number(n, digits = 0, style = "decimal") {
  const key = place + digits + style;
  if (!formats.has(key))
    formats.set(key, new Intl.NumberFormat(place, { style, minimumFractionDigits: digits, maximumFractionDigits: digits }));
  return formats.get(key).format(n);
}
const moment = (date) => date.toLocaleString(place, { dateStyle: "medium", timeStyle: "short" });
const filled = (s, values) =>
  s.replace(/\{(\w+)\}/g, (all, k) => (values[k] == null ? all : typeof values[k] === "number" ? number(values[k]) : values[k]));
/** A text in the chosen language. `values` go where {name} stands. */
const t = (key, values = {}) => filled(words.table[key] ?? key.split("||")[0], values);
/** The same for n things. */
function tn(key, n) {
  const own = words.table[key], forms = own ?? words.en[key];
  const form = own && formOf[lang] ? formOf[lang](n) : n === 1 ? 0 : 1;
  return filled(forms[form], { n });
}
/** Whole sentences, one after the other. */
const sentences = (...all) => all.filter(Boolean).join(lang === "zh" || lang === "ja" ? "" : " ");

// What the page's own file says, with its keys, to say it again when the language changes.
const fixed = [];
function refresh([node, key, name, values]) {
  if (!name) return (node.nodeValue = t(key, values));
  node.setAttribute(name, t(key));
  if (name === "title") node.setAttribute("aria-label", t(key));
}
/** From now on this says `key`, in whatever language. */
function label(node, key, name, values) {
  fixed.push([node, key, name, values]);
  refresh(fixed.at(-1));
}
/** Marks a text that is said by `label`, so that the list of all texts has it. */
const keyed = (key) => key;
function speak(w) {
  words = w;
  lang = w.lang;
  // The way of the person's own region, if it speaks that language.
  place = navigator.language?.split("-")[0] === lang ? navigator.language : lang;
  document.documentElement.lang = lang;
  fixed.forEach(refresh);
}
speak(JSON.parse(document.getElementById("words").textContent));
for (const el of document.body.querySelectorAll("*")) {
  if (el.closest("[translate=no],script,svg")) continue;
  for (const name of ["title", "placeholder", "aria-label"])
    if (el.hasAttribute(name)) label(el, el.getAttribute(name), name);
  for (const node of el.childNodes)
    if (node.nodeType === 3 && /\p{L}/u.test(node.nodeValue)) label(node, el.dataset.t ?? node.nodeValue.trim());
}

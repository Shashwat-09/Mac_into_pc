// The settings window: saving, and the rows and controls every page is made of. Every change is saved at once.
import { call } from "../bridge.js";
import { el, ic, setText, why } from "../panel/parts.js";

const LIVE_MS = 80;

// ---------- saving ----------
export const kept = { all: null };   // the settings as Rust has them
const asked = new Map();  // key -> { value, n } still on its way to Rust
const held = new Set();   // sliders and pickers the hand is on
const draws = {};         // key -> functions that show a value; one setting can have several controls
let count = 0, newest = 0;

export const waiting = () => asked.size;
/** What the control shows: the newest wish, else what is kept. */
export const now = (key) => asked.has(key) ? asked.get(key).value : kept.all?.[key];
export const drawn = (key, fn) => (draws[key] ??= []).push(fn);
export const draw = (key, v) => { for (const f of draws[key] ?? []) f(v); };
export const showRest = () => { for (const key in draws) if (!asked.has(key) && !held.has(key)) draw(key, kept.all[key]); };
export const say = (at, text) => { if (at) at.textContent = text; };
/** Why something the user just did went wrong. It can stand below the edge of the window: then the page moves up to it. */
export const fail = (at, e, words) => { say(at, why(e, words)); at?.scrollIntoView({ block: "nearest" }); };
export const hush = () => { for (const p of document.querySelectorAll(".oops:not(.idle)")) p.textContent = ""; };

/** Saves one change; true when it is kept. `at`: the empty sentence under the row. The control already shows the new value. */
export async function save(patch, at, words = "This could not be saved, so it is back as it was.") {
  const keys = Object.keys(patch), n = ++count;
  if (at) hush();  // one sentence at a time
  if (keys.every((k) => patch[k] === now(k))) return true;
  for (const k of keys) asked.set(k, { value: patch[k], n });
  const mine = () => keys.filter((k) => asked.get(k)?.n === n);
  try {
    const next = await call("set_settings", { patch });
    if (n > newest) { newest = n; kept.all = next; }
    for (const k of mine()) asked.delete(k);
    showRest();
    return true;
  } catch (e) {
    const back = mine();
    if (!back.length) return false;  // a newer change of the same setting is on its way
    for (const k of back) { asked.delete(k); draw(k, kept.all[k]); }
    fail(at, e, words);
    return false;
  }
}

// ---------- the keyboard ----------
/** One thing at a time for a button. It is only dimmed meanwhile: a button that is switched off loses the keyboard. */
export async function busy(b, run) {
  if (b.getAttribute("aria-disabled") === "true") return;
  b.setAttribute("aria-disabled", "true");
  try { await run(); } finally { b.removeAttribute("aria-disabled"); }
}
/** The keyboard on something that is no control: it is read out, and Tab goes on from there. */
export const rest = (node) => { node.tabIndex = -1; node.focus({ preventScroll: true }); };
/** Hides nodes; when one of them has the keyboard, `to` gets it. */
export function hide(nodes, yes, to) {
  const had = yes && nodes.some((n) => n.contains(document.activeElement));
  for (const n of nodes) n.hidden = yes;
  if (had) rest(to);
}

// ---------- rows ----------
/** The page being built, and all that the search finds: { page, name, words, node, key }. */
export const build = { page: -1, known: [] };
/** key: a setting that stands on two pages is found once. */
function know(name, words, node, key) {
  if (build.page < 0 || !name || (key && build.known.some((k) => k.key === key))) return;
  build.known.push({ page: build.page, name, words: `${name} ${words ?? ""}`.toLowerCase(), node, key });
}
let ids = 0;
/** A row: name, a line under it, control at the right. also: more words for the search. */
export function row(name, note, control, { also = "", key, sign, tick } = {}) {
  const id = "r" + ++ids, at = el("p", { class: "oops", role: "alert" });
  const main = tick ?? control?.matches?.("[role=switch], .popb") ? tick ?? control : null;
  const label = main ? el("label", { id, for: id + "c" }, name) : el("span", { id }, name), text = note && el("p", { class: "cap", id: id + "n" }, note);
  if (main) { main.id = id + "c"; main.setAttribute("aria-labelledby", main.matches(".popb") ? `${id} ${id}c` : id); if (note) main.setAttribute("aria-describedby", id + "n"); }
  const line = el("div", { class: "line" }, ...(tick ? [tick] : []), ...(sign ? [sign] : []), el("div", { class: "say" }, label, ...(text ? [text] : [])), ...(control ? [control] : []));
  const node = el("div", { class: "set" }, line, at);
  know(name, `${note ?? ""} ${also}`, node, key);
  return { node, at, label, note: text, id };
}
/** A row whose choices need the whole width: they stand under the name. */
export function wide(name, note, choices, more) {
  const r = row(name, note, null, more);
  choices.classList.add("below");
  choices.setAttribute("aria-labelledby", r.label.id);
  r.at.before(choices);
  return r;
}
export const group = (...rows) => el("div", { class: "wgroup" }, ...rows.map((r) => r.node ?? r));
/** The name over a group. The search and old names of pages lead to it. */
export function head(name, also = "") {
  const node = el("h2", {}, name);
  know(name, also, node);
  return node;
}

/** key -> [{ page, at, idle }]: where to say that Windows did not let it start, and that it is on but does not run. */
export const places = {};
function tells(keys, r) {
  const idle = el("p", { class: "oops idle", role: "status" });
  r.at.before(idle);
  r.idle = idle;
  for (const k of keys) (places[k] ??= []).push({ page: build.page, at: r.at, idle });
}

/** key: one setting, or several that go together. Then the first is the main one: the switch shows that one, off is off for all of
 *  them, and on leaves off what somebody has switched off alone. The line under the name says so then.
 *  shown, value: for a setting that is more than on and off, what counts as on, and what the switch stands for.
 *  needs: [key, words, fits]: while that setting is off (or does not fit) this one is dimmed and shows off, and the line under the name says why (words "": the row above says it).
 *  box: the words beside a checkbox in place of a switch. item: the row of a list, with the checkbox in front and this sign. */
export const wishes = [];   // of the switches on the welcome: () => [key, value] for each setting, just as the switch shows it
export function flip(key, name, note, { shown = Boolean, value = (on) => on, needs, also, box, item, sign, end } = {}) {
  const keys = [key].flat(), main = keys[0], several = keys.length > 1, state = {};
  const b = el("button", { class: box || item ? "tick" : "switch", role: box || item ? "checkbox" : "switch", "aria-checked": "false", "data-key": main });
  const line = note || (needs ? " " : ""), r = box ? row(name, line, el("label", { class: "tickl" }, b, box), { also: `${box} ${also ?? ""}`, key: main }) : item ? row(name, line, end, { also, key: main, sign: item, tick: b }) : row(name, line, b, { also, key: main, sign });
  if (box) { b.setAttribute("aria-label", `${name}: ${box}`); if (r.note) b.setAttribute("aria-describedby", r.note.id); }
  let before = null, fits = true;   // before: how the parts stood when the switch went off
  const put = () => b.setAttribute("aria-checked", String(fits && !!state[main]));
  for (const k of keys) drawn(k, (v) => {
    state[k] = shown(v);
    put();
    if (several) setText(r.note, state[main] && keys.some((x) => !state[x]) ? "Some of it is off: see Settings." : note);
  });
  if (build.page < 0) wishes.push(() => keys.map((k) => [k, several && !state[main] ? false : now(k)]));
  tells(keys, r);
  // It keeps its place in the tab order, so that the reason is read out too.
  if (needs) drawn(needs[0], (v) => {
    fits = (needs[2] ?? Boolean)(v);
    put();
    fits ? b.removeAttribute("aria-disabled") : b.setAttribute("aria-disabled", "true");
    r.node.classList.toggle("dim", !fits);
    setText(r.note, fits ? note : needs[1] || note); r.note.hidden = !r.note.textContent;
    r.idle.hidden = !fits;
  });
  b.addEventListener("click", () => {
    if (b.getAttribute("aria-disabled") === "true") return;
    const on = b.getAttribute("aria-checked") !== "true";
    if (several && !on) before = { ...state };
    const patch = Object.fromEntries(keys.map((k) => [k, several ? on && (before?.[k] ?? true) : value(on)]));
    for (const k of keys) draw(k, patch[k]);
    save(patch, r.at);
  });
  return r;
}

/** A button at the right of a row, or under a card. run: may fail; the sentence stands under the row then. */
export function deed(text, run, bad, more = {}) {
  const b = el("button", { class: "btn", ...more }, text);
  b.at = null;
  b.addEventListener("click", () => busy(b, async () => {
    hush();
    try { await run(); } catch (e) { fail(b.at, e, bad); }
  }));
  return b;
}
export function deedRow(name, note, button, more) {
  const r = row(name, note, button, more);
  button.at = r.at;
  if (r.note) button.setAttribute("aria-describedby", r.note.id);
  return r;
}

/** One of a few. nodes: buttons with data-value. The arrows choose, as in every radio group. kids: what the group holds, when it is more than the choices. */
export function radios(key, cls, nodes, at, kids = nodes) {
  const set = el("div", { class: cls, role: "radiogroup", "data-key": key }, ...kids);
  for (const b of nodes) b.setAttribute("role", "radio");
  const there = () => nodes.filter((b) => !b.hidden);
  drawn(key, (v) => {
    const here = nodes.find((b) => b.dataset.value === String(v));
    for (const b of nodes) { b.setAttribute("aria-checked", String(b === here)); b.tabIndex = b === (here ?? there()[0]) ? 0 : -1; }
  });
  const choose = (b) => { b.focus(); draw(key, b.dataset.value); save({ [key]: b.dataset.value }, at()); };
  set.addEventListener("click", (e) => { const b = e.target.closest("[role=radio]"); if (b) choose(b); });
  set.addEventListener("keydown", (e) => {
    const all = there(), i = all.indexOf(document.activeElement), by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (i < 0 || !by) return;
    e.preventDefault();
    choose(all[(i + by + all.length) % all.length]);
  });
  return set;
}
/** Choices with a drawing each: [value, name, ...drawings]. under: below the name, else at the right of it. */
export function picks(key, name, note, items, { under = true, cls = "", also } = {}) {
  let r;
  const set = radios(key, "picks " + cls, items.map(([value, text, ...art]) => el("button", { class: "pick", "data-value": value }, el("span", { class: "art" }, ...art), el("span", { class: "of" }, text))), () => r.at);
  r = under ? wide(name, note, set, { key, also }) : row(name, note, set, { key, also });
  set.setAttribute("aria-labelledby", r.label.id);
  if (!under) r.node.classList.add("high");
  return r;
}

// ---------- pop-up button ----------
let shut = () => {};
/** The menu of a pop-up button, as on the Mac: the chosen line lies over the button. */
function choose(button, names, at, pick) {
  shut();
  const frame = document.querySelector(".frame"), b = button.getBoundingClientRect();
  const rows = names.map((n, i) => el("button", { class: "row", role: "option", "aria-selected": String(i === at), tabindex: "-1", onclick: () => { shut(); pick(i); } }, el("i", { class: "ic", "aria-hidden": "true" }, i === at ? ic("check").textContent : ""), el("span", { class: "cut" }, n)));
  const box = el("div", { class: "popm scroll", role: "listbox", "aria-labelledby": button.getAttribute("aria-labelledby") }, ...rows);
  frame.append(box);
  button.setAttribute("aria-expanded", "true");
  const w = box.offsetWidth, h = box.offsetHeight, lit = rows[Math.max(0, at)];
  box.style.left = Math.max(8, Math.min(innerWidth - w - 8, b.left - 24)) + "px";
  box.style.top = Math.max(8, Math.min(innerHeight - h - 8, b.top + b.height / 2 - lit.offsetTop - lit.offsetHeight / 2)) + "px";
  let typed = "", typedAt = 0;
  const to = (i) => rows[(i + rows.length) % rows.length].focus();
  const away = (e) => { if (!box.contains(e.target)) { shut(); e.preventDefault(); e.stopPropagation(); } };
  const lost = () => shut();
  shut = () => {
    shut = () => {};
    const inside = box.contains(document.activeElement);
    box.remove(); button.removeAttribute("aria-expanded");
    removeEventListener("pointerdown", away, true); removeEventListener("blur", lost); removeEventListener("resize", lost);
    if (inside) button.focus({ preventScroll: true });
  };
  addEventListener("pointerdown", away, true); addEventListener("blur", lost); addEventListener("resize", lost);
  box.addEventListener("pointermove", (e) => { const r = e.target.closest(".row"); if (r && r !== document.activeElement) r.focus({ preventScroll: true }); });
  box.addEventListener("keydown", (e) => {
    const i = rows.indexOf(document.activeElement), next = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: -1 }[e.key];
    if (next !== undefined) to(next);
    else if (e.key === "Escape" || e.key === "Tab") shut();
    else if (e.key.length === 1 && e.key !== " " && !e.ctrlKey && !e.altKey) {
      typed = (performance.now() - typedAt < 800 ? typed : "") + e.key.toLowerCase(); typedAt = performance.now();
      const hit = names.findIndex((n) => n.toLowerCase().startsWith(typed));
      if (hit >= 0) to(hit);
    } else if (e.key === "Enter" || e.key === " " || (e.ctrlKey && e.key.toLowerCase() === "w") || (e.altKey && e.key === "F4")) return;
    e.preventDefault(); e.stopPropagation();   // nothing behind the menu moves
  });
  lit.focus({ preventScroll: true });
}
/** The button alone. items(list): the names; at: the chosen one; pick(i): what a choice does. */
export function popButton(pick) {
  const word = el("span", { class: "cut" }), b = el("button", { class: "popb", "aria-haspopup": "listbox" }, word);
  let names = [], at = -1;
  const put = () => setText(word, names[at] ?? "");
  const open = () => { if (names.length) choose(b, names, at, (i) => { b.put(i); pick(i); }); };
  b.addEventListener("click", open);
  b.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); open(); } });
  return Object.assign(b, { items(list) { names = list; put(); }, put(i) { at = i; put(); }, at: () => at });
}
/** One of a few values. items: [value, name]. `other` names a saved value that is not among them. */
export function pop(key, name, note, items, { other, also } = {}) {
  let list = [];
  const b = popButton((i) => { const v = list[i][0]; draw(key, v); save({ [key]: v }, r.at); });
  b.dataset.key = key;
  const r = row(name, note, b, { also: `${items.map(([, text]) => text).join(" ")} ${also ?? ""}`, key });
  const fill = (next) => { list = next; b.items(list.map(([, text]) => text)); };
  const put = (v) => {
    let at = list.findIndex(([x]) => x === v);
    if (at < 0 && other) { fill([...items, [v, other(v)]]); at = list.length - 1; }
    b.put(at);
  };
  fill(items);
  drawn(key, put);
  tells([key], r);
  return Object.assign(r, { button: b, items(next) { items = next; fill(next); if (kept.all) put(now(key)); } });
}

// ---------- sliders and pickers ----------
/** A control that moves under the hand: sends at most every 80 ms, and always its last value.
 *  id: what is held meanwhile; show(): the control and all that goes with it; done(): the hand is off. */
export function trickle(input, id, { show, send, done = () => {} }) {
  let timer = 0, last = -Infinity, over = false;
  const go = () => {
    timer = 0; last = performance.now();
    if (over) held.delete(id);
    send();
  };
  // A drag that ends where it began sends no change event, so letting go and leaving count as the end too.
  const end = () => {
    if (!held.has(id)) return;
    over = true;
    if (timer) return;  // the last value goes out first, then the control is free
    held.delete(id);
    done();
  };
  input.addEventListener("input", () => {
    over = false; held.add(id); show();
    timer ||= setTimeout(go, Math.max(0, LIVE_MS - (performance.now() - last)));
  });
  for (const name of ["change", "blur"]) input.addEventListener(name, end);
  for (const name of ["pointerup", "pointercancel"]) addEventListener(name, end);
}
export const isHeld = (id) => held.has(id);
export const trickleKey = (input, key, read, at) => trickle(input, key, { show: () => draw(key, read()), send: () => save({ [key]: read() }, at()), done: () => { if (!asked.has(key)) draw(key, kept.all[key]); } });

/** A slider over a real range input. says(v): what is read out. marks: how many small dots lie under it. */
export function range(label, min, max, says, { step = 1, marks = 2, more = {} } = {}) {
  const input = el("input", { type: "range", min, max, step, "aria-label": label, ...more });
  const dots = el("span", { class: "dots" }, ...Array.from({ length: marks }, () => el("i")));
  const node = el("div", { class: "slider" }, el("span", { class: "line" }), dots, input);
  const put = (v) => {
    input.value = v;
    input.setAttribute("aria-valuetext", says(v));
    node.style.setProperty("--p", `calc(10px + (100% - 20px) * ${(v - min) / (max - min)})`);  // the knob lies under the pointer
  };
  return { node, input, put };
}
/** A slider for one setting. to, from: between the setting and a number. */
export function slide(key, label, min, max, says, { to = Number, from = Number, ...more } = {}) {
  const s = range(label, min, max, says, { ...more, more: { "data-key": key } });
  s.at = null;
  drawn(key, (v) => s.put(to(v)));
  trickleKey(s.input, key, () => from(+s.input.value), () => s.at);
  return s;
}

// The full-screen Launchpad: pages of icons in the user's own order, folders, and one page of results while something is typed.
import { call, on, dress, iconUrl, live, relight, sharp, wallpaperUrl } from "./bridge.js";
import { glyph, paint } from "./icons.js";
import { followIcon } from "./finder/folders.js";

const $ = (id) => document.getElementById(id);
const root = document.documentElement, main = $("main"), field = $("q"), note = $("note"), undo = $("undo"), stage = $("stage"), track = $("track"), dots = $("dots");
const folder = $("folder"), nameBox = $("name"), inside = $("inside"), shelf = $("shelf"), menu = $("menu");

const SLIDE = 260, START = 6, JOIN = 350, YIELD = 130, EDGE = 48, TURN = 500, NEW_NAME = "New folder";
const az = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
/** For comparing: without the accents of Latin, Greek and Cyrillic. The vowel signs of Indian scripts are letters of their own and stay. */
const plain = (s) => s.normalize("NFD").replace(/[\u0300-\u036f\u200c\u200d]/g, "").toLowerCase();
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const why = (e, fallback) => typeof e === "string" && e.trim() && e.length <= 90 ? e : fallback;
const make = (tag, cls, ...kids) => { const n = document.createElement(tag); if (cls) n.className = cls; n.append(...kids); return n; };
const icon = (name) => { const i = make("i", "ic", glyph(name)); i.ariaHidden = "true"; return i; };

let apps = new Map();       // target -> { id, name, key, words, el, pic, near() }
const boxes = new Map();    // folder id -> the same for its tile
let grid = null;            // { order, folders } as in grid.json; null until it could be read
let list = [];              // ids on the pages, in screen order
let page = 0, from = 0;     // from: the page that is still sliding away
let open = null;            // the folder that is open
let drag = null, pan = null, press = null, swallow = false;
let verdict = "", launching = false, loads = 0;
let out = { cols: 7, rows: 5, cw: 200, ch: 158, x: 0, w: 0, size: 96 }, inn = { cols: 4, cw: 148, ch: 132, x: 0 };

// ---------- order ----------
const folderOf = (id) => grid?.folders.find((f) => f.id === id);
const members = (f) => f.items.filter((i) => apps.has(i));
const nameOf = (id) => apps.get(id)?.name ?? folderOf(id)?.name ?? "";
const byName = (a, b) => az.compare(nameOf(a), nameOf(b));
/** What stands on the pages: the user's order, then everything new by name. Apps that are gone stay in the grid, unseen. */
function tops() {
  const hidden = new Set(grid?.folders.flatMap((f) => f.items));
  const known = new Set([...[...apps.keys()].filter((i) => !hidden.has(i)), ...(grid?.folders ?? []).filter((f) => members(f).length).map((f) => f.id)]);
  const own = (grid?.order ?? []).filter((i) => known.delete(i));
  return [...own, ...[...known].sort(byName)];
}
/** From now on the order is the user's own, not by name. */
const settle = () => { const all = tops(), had = new Set(grid.order); grid.order.push(...all.filter((i) => !had.has(i))); };
/** Puts id before the i-th of the others that can be seen. Those that cannot keep their neighbours. */
function put(ids, seen, id, i) {
  const rest = seen.filter((v) => v !== id), to = ids.filter((v) => v !== id);
  to.splice(i < rest.length ? to.indexOf(rest[i]) : rest.length ? to.indexOf(rest.at(-1)) + 1 : to.length, 0, id);
  return to;
}
function takeOut(f, id) {
  f.items = f.items.filter((i) => i !== id);
  const at = grid.order.indexOf(f.id), left = members(f).length < 2;
  if (at >= 0) grid.order.splice(at, left ? 1 : 0, ...(left ? [...f.items, id] : []));
  if (at >= 0 && !left) grid.order.splice(at + 1, 0, id);
  if (left) grid.folders = grid.folders.filter((g) => g !== f);
}
function join(to, id) {
  grid.order = grid.order.filter((i) => i !== id);
  const f = folderOf(to);
  if (f) return f.items.push(id);
  const made = { id: `folder:${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`, name: NEW_NAME, items: [to, id] };
  grid.folders.push(made);
  grid.order[grid.order.indexOf(to)] = made.id;
}

let edits = 0, unsaved = 0, queue = Promise.resolve();
/** One after the other, so that the last change is the one that stays. */
function save() {
  const mine = ++edits, sent = structuredClone(grid);
  unsaved++;
  queue = queue.then(() => call("grid_set", { grid: sent }))
    .then((g) => { if (mine === edits && !drag && !open && g?.order) { grid = g; render(); } }, (e) => tell(why(e, "The new order could not be saved.")))
    .finally(() => { unsaved--; });
}

// ---------- icons ----------
/** Windows draws a thin frame around a picture that is too small for the size asked. Finds it, and shows only what is in it, larger. */
const eye = new OffscreenCanvas(64, 64).getContext("2d", { willReadFrequently: true });
function unframe(img) {
  let px;
  try { eye.clearRect(0, 0, 64, 64); eye.drawImage(img, 0, 0, 64, 64); px = eye.getImageData(0, 0, 64, 64).data; } catch { return; }
  const a = (x, y) => px[(y * 64 + x) * 4 + 3];
  const ring = (d, test) => { let n = 0; for (let i = d; i < 64 - d; i++) n += test(a(i, d)) + test(a(i, 63 - d)) + test(a(d, i)) + test(a(63 - d, i)); return n / (4 * (64 - 2 * d)); };
  const line = Math.max(ring(0, (v) => v > 12), ring(1, (v) => v > 12));
  if (line < .9 || ring(5, (v) => v < 8) < .97) return;
  let least = 32;
  for (let y = 5; y < 59; y++) for (let x = 5; x < 59; x++) if (a(x, y) > 24) least = Math.min(least, x, y, 63 - x, 63 - y);
  if (least >= 30) return;
  img.style.clipPath = "inset(6%)";
  img.style.transform = `scale(${Math.min(2, 60 / (64 - 2 * least)).toFixed(2)})`;
}
function picture(target, size, failed) {
  const img = new Image();
  img.alt = ""; img.draggable = false; img.decoding = "async"; img.crossOrigin = "anonymous";
  // One that only stands in is followed until the real icon is there, which comes into the same picture.
  img.onload = () => { img.style.clipPath = img.style.transform = ""; unframe(img); followIcon(img); };
  img.onerror = () => { if (img.crossOrigin) { img.removeAttribute("crossorigin"); img.src = iconUrl(target, size); } else failed(img); };
  img.src = iconUrl(target, size);
  return img;
}
function tileOf(id, name, pic) {
  const label = make("span", "name cut", name), el = make("button", "app", pic, label);
  el.dataset.id = id; el.tabIndex = -1;
  return { id, name, el, pic, label };
}
function appTile({ name, target }) {
  const t = tileOf(target, name, make("span", "pic"));
  t.key = plain(name); t.words = t.key.split(/[^\p{L}\p{M}\p{N}]+/u);
  t.near = () => { if (!t.pic.firstChild) t.pic.append(picture(target, sharp(out.size), () => { t.pic.classList.add("none"); t.pic.replaceChildren(icon("apps")); })); };
  // An icon that did not come gets another try at the next opening.
  t.again = () => { if (t.pic.classList.contains("none")) { t.pic.classList.remove("none"); t.pic.replaceChildren(); } };
  return t;
}
function boxTile(f) {
  let t = boxes.get(f.id);
  if (!t) boxes.set(f.id, t = tileOf(f.id, f.name, make("span", "pic box")));
  const seen = members(f), nine = seen.slice(0, 9), key = nine.join("\n");
  t.name = f.name;
  if (t.label.textContent !== f.name) t.label.textContent = f.name;
  t.el.ariaLabel = `${f.name}, folder with ${seen.length} ${seen.length === 1 ? "app" : "apps"}`;
  if (t.shows !== key) { t.shows = key; t.pic.replaceChildren(); }
  t.near = () => { if (!t.pic.firstChild) t.pic.append(...nine.map((i) => picture(i, sharp(out.size * .804 * .24), (img) => img.replaceWith(icon("apps"))))); };
  return t;
}
const tile = (id) => apps.get(id) ?? boxTile(folderOf(id));

// ---------- pages ----------
const typed = () => field.value.trim();
const per = () => out.cols * out.rows;
const pages = () => Math.max(1, Math.ceil(list.length / per()));

/** The whole text first: at the start, at a word, anywhere. Then its words in any order: all at the start of a word, or anywhere. */
function find(text) {
  const parts = text.split(/\s+/), q = parts.join(" "), starts = (a, p) => a.words.some((w) => w.startsWith(p)) || a.key.includes(" " + p);
  const rank = (a) => (a.key.startsWith(q) ? 0 : starts(a, q) ? 1 : a.key.includes(q) ? 2 : parts.every((p) => starts(a, p)) ? 3 : parts.every((p) => a.key.includes(p)) ? 4 : 5);
  return [...apps.values()].map((a) => [rank(a), a]).filter(([r]) => r < 5).sort((x, y) => x[0] - y[0] || az.compare(x[1].name, y[1].name)).map(([, a]) => a.id);
}
/** The same elements in the same order as on the screen, for the Tab key and screen readers. */
function hold(parent, ids) {
  const want = ids.map((i) => tile(i).el);
  if (want.length === parent.childElementCount && want.every((e, i) => parent.children[i] === e)) return;
  const at = document.activeElement;
  parent.replaceChildren(...want);
  if (at !== document.activeElement && at?.isConnected) at.focus({ preventScroll: true });
}
/** Places and sizes are whole pixels of the screen: an icon between two of them is drawn soft. */
const snap = (n, how = "floor") => Math[how](n * devicePixelRatio) / devicePixelRatio;
/** The width of a column of about `wide` with the same whole pixels left and right of its icon. */
const around = (size, wide) => size + 2 * snap((wide - size) / 2);
const at = (g, i, x = 0) => `translate(${x + g.x + (i % g.cols) * g.cw}px, ${Math.floor(i / g.cols) * g.ch}px)`;

function place(slide = false) {
  const n = per(), last = pages() - 1, q = typed();
  page = clamp(page, 0, last); from = clamp(from, 0, last);
  if (!drag) hold(track, list);
  const lo = Math.min(page, from) - 1, hi = Math.max(page, from) + 1, focus = list.indexOf(document.activeElement?.dataset?.id), stop = Math.floor(focus / n) === page ? focus : page * n;
  for (const [i, id] of list.entries()) {
    const t = tile(id), p = Math.floor(i / n), near = p >= lo && p <= hi;
    if (near) t.near();
    t.el.style.transform = at(out, i % n, p * out.w);
    t.el.classList.toggle("far", !near);
    t.el.classList.toggle("first", !!q && !i);
    t.el.tabIndex = i === stop ? 0 : -1;
  }
  track.classList.toggle("slides", slide);
  track.style.transform = `translateX(${-page * out.w}px)`;
  dots.style.visibility = last ? "" : "hidden";
  while (dots.childElementCount > last + 1) dots.lastChild.remove();
  while (dots.childElementCount <= last) dots.append(make("button"));
  for (const [i, d] of [...dots.children].entries()) {
    d.ariaLabel = d.title = `Page ${i + 1} of ${last + 1}`;
    i === page ? d.setAttribute("aria-current", "page") : d.removeAttribute("aria-current");
  }
}
let slid = 0;
function turn(to) {
  to = clamp(to, 0, pages() - 1);
  from = page; page = to;
  place(true);
  clearTimeout(slid);
  slid = setTimeout(() => { from = page; if (!pan?.on) place(true); if (drag) aim(); }, still() ? 0 : SLIDE + 20);
}
function render() {
  const q = plain(typed()), all = q ? find(q) : tops();
  list = q ? all.slice(0, per()) : all;
  place();
  if (open) layFolder();
  return all.length;
}
function measure() {
  const w = stage.clientWidth, h = stage.clientHeight;
  if (!w || !h) return;
  // Seven by five as on the Mac. On a small screen the icons get smaller first, then there are fewer of them.
  const cols = clamp(Math.floor(w * .92 / 100), 3, 7), rows = clamp(Math.floor(h / 86), 2, 5), wide = Math.min(210, w * .88 / cols), ch = snap(h / rows), size = snap(clamp(Math.min(ch - 32, wide - 16), 48, 96)), cw = around(size, wide);
  const first = page * per();
  out = { cols, rows, cw, ch, x: snap((w - cols * cw) / 2), w: snap(w, "ceil"), size, pad: Math.max(0, snap((ch - size - 22) / 2)) };
  inn.size = size; inn.ch = snap(size + 22 + 24); inn.pad = snap(12);
  root.style.setProperty("--icon", size + "px");
  for (const [box, g] of [[track, out], [shelf, inn]]) { box.style.setProperty("--cw", g.cw + "px"); box.style.setProperty("--ch", g.ch + "px"); box.style.setProperty("--pad", g.pad + "px"); }
  from = page = Math.floor(first / per());
  freshen();                               // another size asks for other pictures
  render();
}

// ---------- the line under the field ----------
let noteTimer = 0;
/** ms 0: stays until something else is said. */
function tell(text, { ms = 6000, back = null } = {}) {
  clearTimeout(noteTimer);
  note.textContent = text;
  undo.hidden = !back; undo.onclick = back && (() => { field.focus(); tell(""); back(); });
  if (text && ms) noteTimer = setTimeout(() => tell(""), ms);
}
function filter() {
  from = page = 0;
  const found = render();
  if (!apps.size) return tell(verdict, { ms: 0 });
  tell(!found ? "No Results" : found > list.length ? `The best ${list.length} of ${found} apps.` : "", { ms: 0 });
}

async function load() {
  const mine = ++loads, seen = edits;
  if (!apps.size) { verdict = "Reading your apps"; tell(verdict, { ms: 0 }); }
  const [a, g] = await Promise.allSettled([call("apps"), call("grid_get")]);
  if (mine !== loads) return;
  if (drag) { drag.reload = true; return; }
  if (g.status === "fulfilled" && g.value?.folders && !unsaved && seen === edits && !open) grid = g.value;
  if (a.status === "rejected") { verdict = "The list of apps could not be read."; tell(verdict, { ms: apps.size ? 6000 : 0 }); return; }
  const next = new Map();
  // Two apps can share a target: then the second goes by target and name.
  for (const app of a.value) { const id = next.has(app.target) && next.get(app.target).name !== app.name ? app.target + "\n" + app.name : app.target; if (!next.has(id)) { const old = apps.get(id); next.set(id, old?.name === app.name ? old : Object.assign(appTile(app), { id, target: app.target })); next.get(id).el.dataset.id = id; } }
  apps = next;
  verdict = "No apps were found.";
  if (open && !folderOf(open.id)) closeFolder();
  const keep = page;
  if (typed() || !apps.size || note.textContent === "Reading your apps") filter();
  from = page = keep;
  render();
}

// ---------- actions ----------
const leave = () => Promise.resolve(call("close_me")).catch(() => tell("The app grid could not be closed."));
async function launch(id) {
  const t = apps.get(id);
  if (!t || launching) return;
  launching = true;
  t.el.classList.add("asked");
  try { await call("launch", { target: t.target }); await call("close_me"); }
  catch (e) { closeFolder(); tell(why(e, `${t.name} could not be opened.`)); }
  t.el.classList.remove("asked");
  launching = false;
}
async function pin(t) {
  let said = `${t.name} is in the dock.`;
  try { await call("dock_pin", { target: t.target, name: t.name, kind: "app" }); } catch (e) { said = why(e, `${t.name} could not be added to the dock.`); }
  closeFolder(); tell(said);
}
function sortByName() {
  if (!grid) return tell("The order of your apps could not be read.");
  if (!grid.order.length) return tell("The apps are in order by name.");
  const before = structuredClone(grid);
  grid.order = [];
  turn(0); render(); save();
  tell("Sorted by name.", { ms: 8000, back: () => { grid = before; render(); save(); } });
}
/** The other way to see all apps: the smaller window. */
async function inWindow() {
  try { await call("set_settings", { patch: { apps_style: "window" } }); await call("open_window", { name: "launchpad" }); await call("close_me"); }
  catch (e) { tell(why(e, "The window could not open.")); }
}
function remove(id) {
  const f = open;
  takeOut(f, id);
  if (!grid.folders.includes(f)) closeFolder();
  render(); save();
  if (open) folder.focus();
}

// ---------- an open folder ----------
function layFolder(settled = !drag) {
  const ids = members(open), n = ids.length;
  inn.cols = n < 4 ? 3 : n < 9 ? 4 : 5;
  inn.cw = around(inn.size, Math.min(148, (innerWidth - 80) / inn.cols));
  shelf.style.setProperty("--cw", inn.cw + "px");
  shelf.style.width = inn.cols * inn.cw + "px";
  shelf.style.height = Math.ceil(n / inn.cols) * inn.ch + "px";
  if (settled) hold(shelf, ids);
  for (const [i, id] of ids.entries()) { const t = tile(id); t.near(); t.el.classList.remove("far", "first"); t.el.style.transform = at(inn, i); t.el.tabIndex = i ? -1 : 0; }
}
function openFolder(f, keys) {
  open = f;
  tell("");
  nameBox.value = f.name;
  folder.hidden = false; main.inert = true; main.classList.add("behind");
  layFolder();
  inside.scrollTop = 0;
  keys ? shelf.firstElementChild?.focus({ preventScroll: true }) : folder.focus();
  if (still()) return;
  const a = tile(f.id).pic.getBoundingClientRect(), b = folder.getBoundingClientRect();
  folder.style.transformOrigin = `${a.x + a.width / 2 - b.x}px ${a.y + a.height / 2 - b.y}px`;
  folder.animate({ transform: ["scale(.3)", "none"], opacity: [0, 1] }, { duration: 180, easing: "cubic-bezier(.2, .8, .2, 1)" });
}
function rename() {
  const name = nameBox.value.trim();
  if (!open || !name || name === open.name) { if (open) nameBox.value = open.name; return; }
  open.name = nameBox.value = name;
  boxTile(open);
  save();
}
function closeFolder() {
  if (!open) return;
  rename();
  const id = open.id;
  open = null;
  folder.hidden = true; main.inert = false; main.classList.remove("behind");
  render();
  if (!drag) (folderOf(id) ? tile(id).el : field).focus({ preventScroll: true });
}

// ---------- dragging an icon ----------
function lift(e) {
  if (!grid) { press = null; return tell("The order of your apps could not be read."); }
  const { id, x, y } = press, before = structuredClone(grid), t = tile(id), r = t.pic.getBoundingClientRect();
  settle();
  const ghost = make("div", "ghost", t.pic.cloneNode(true));
  document.body.append(ghost);
  drag = { id, ghost, before, settled: JSON.stringify(grid), dx: x - r.x, dy: y - r.y, x: e.clientX, y: e.clientY };
  t.el.classList.add("held");
  document.body.classList.add("sorting");
  tell("");
}
function dragTo(x, y) {
  drag.x = x; drag.y = y;
  drag.ghost.style.transform = `translate(${x - drag.dx}px, ${y - drag.dy}px) scale(1.06)`;
  if (open) {
    const r = folder.getBoundingClientRect();
    if (x < r.left - 10 || x > r.right + 10 || y < r.top - 10 || y > r.bottom + 10) { const f = open; takeOut(f, drag.id); closeFolder(); }
    return aim();
  }
  const side = x < EDGE ? -1 : x > innerWidth - EDGE ? 1 : 0;
  if (side !== drag.side) {
    drag.side = side;
    clearInterval(drag.edge);
    if (side) drag.edge = setInterval(() => turn(page + side), TURN);
  }
  aim();
}
function slotAt(x, y) {
  const r = stage.getBoundingClientRect(), { cols, rows, cw, ch } = out;
  return page * per() + clamp(Math.floor((y - r.top) / ch), 0, rows - 1) * cols + clamp(Math.floor((x - r.left - out.x) / cw), 0, cols - 1);
}
/** What lies under the pointer: the middle of another icon, or a place between two. */
function aim() {
  const { id, x, y } = drag, g = open ? inn : out, r = (open ? shelf : stage).getBoundingClientRect(), ids = open ? members(open) : list;
  const cx = (x - r.left - g.x) / g.cw, cy = (y - r.top) / g.ch, col = clamp(Math.floor(cx), 0, g.cols - 1), row = clamp(Math.floor(cy), 0, open ? 1e3 : g.rows - 1);
  const other = ids[(open ? 0 : page * per()) + row * g.cols + col], rest = ids.filter((i) => i !== id);
  if (other === id || drag.side) return want("");
  const reach = g.size * .38, middle = other && Math.abs((cx - col - .5) * g.cw) < reach && Math.abs((cy - row) * g.ch - g.pad - g.size / 2) < reach;
  if (middle && !open && apps.has(id)) {
    const go = () => { drag.into = other; tile(other).el.classList.add("into"); };
    return want("into " + other, go, folderOf(other) ? 0 : JOIN);
  }
  const to = other ? rest.indexOf(other) + (cx - col > .5) : rest.length;
  if (to === ids.indexOf(id)) return want("");
  want("to " + to, () => {
    if (open) open.items = put(open.items, ids, id, to); else grid.order = put(grid.order, ids, id, to);
    render();
    aim();
  }, YIELD);
}
/** Does it when the pointer has wanted the same thing for a while: icons that only lie on the way stay where they are. */
function want(key, go, ms) {
  if (drag.key === key) return;
  drag.key = key;
  clearTimeout(drag.timer);
  if (drag.into) { tile(drag.into).el.classList.remove("into"); drag.into = null; }
  if (!go) return;
  if (!ms) return go();
  drag.timer = setTimeout(() => { if (key.startsWith("to")) drag.key = ""; go(); }, ms);
}
function drop(keep) {
  const d = drag, into = d.into;
  want("");
  clearInterval(d.edge);
  drag = null;
  if (keep && into) join(into, d.id);
  // Let go before the others could make room, right after the page turned: it belongs on the page that is showing.
  else if (keep && !open && Math.floor(list.indexOf(d.id) / per()) !== page) grid.order = put(grid.order, list, d.id, slotAt(d.x, d.y));
  const changed = keep && JSON.stringify(grid) !== d.settled;
  if (!changed) {
    const id = open?.id;
    grid = d.before;
    if (id) open = folderOf(id);
  }
  // The others may still be on their way: their elements change places in the page only afterwards.
  const t = tile(into && changed ? grid.folders.find((f) => f.items.includes(d.id)).id : d.id);
  render();
  const end = () => { d.ghost.remove(); apps.get(d.id)?.el.classList.remove("held"); boxes.get(d.id)?.el.classList.remove("held"); if (!drag) document.body.classList.remove("sorting"); };
  const b = t.pic.getBoundingClientRect();
  if (still() || !b.width) end();
  else d.ghost.animate({ transform: [d.ghost.style.transform, into && changed ? `translate(${b.x}px, ${b.y}px) scale(.3)` : `translate(${b.x}px, ${b.y}px)`] }, { duration: 160, easing: "cubic-bezier(.2, .8, .2, 1)", fill: "forwards" }).finished.then(end, end);
  if (changed) save();
  if (d.reload) load();
}

// ---------- mouse ----------
const GROUND = "input, .dots, .note button, .menu, .folder";
addEventListener("pointerdown", (e) => {
  swallow = !menu.hidden && !menu.contains(e.target);  // this click only puts the menu away
  if (swallow) closeMenu();
  if (e.button || drag || swallow) return;
  const id = e.target.closest(".app")?.dataset.id;
  if (id || (!open && !e.target.closest(GROUND))) press = { id, x: e.clientX, y: e.clientY, t: e.timeStamp, pointer: e.pointerId };
}, true);
addEventListener("pointermove", (e) => {
  if (press && e.pointerId === press.pointer) {
    const dx = e.clientX - press.x, dy = e.clientY - press.y;
    if (Math.hypot(dx, dy) < START) return;
    if (typed()) { press = null; return; }
    swallow = true;
    try { root.setPointerCapture(e.pointerId); } catch { /* the pointer is already up */ }
    if (press.id) lift(e);
    else pan = { ...press, on: true };
    press = null;
  }
  if (drag) dragTo(e.clientX, e.clientY);
  if (pan) {
    const dx = e.clientX - pan.x, over = (dx > 0 && !page) || (dx < 0 && page === pages() - 1);
    track.classList.remove("slides");
    track.style.transform = `translateX(${-page * out.w + dx * (over ? .25 : 1)}px)`;
  }
});
addEventListener("pointerup", (e) => {
  press = null;
  if (drag) drop(true);
  if (pan) {
    const dx = e.clientX - pan.x, fast = Math.abs(dx) / Math.max(1, e.timeStamp - pan.t) > .5;
    pan = null;
    turn(page - (Math.abs(dx) > out.w * .18 || (fast && Math.abs(dx) > 30) ? Math.sign(dx) : 0));
  }
});
const stop = () => { press = null; if (drag) drop(false); if (pan) { pan = null; turn(page); } };
addEventListener("pointercancel", stop);
addEventListener("blur", () => { stop(); closeMenu(false); });

addEventListener("click", (e) => {
  if (swallow) { swallow = false; return; }
  const item = e.target.closest(".menu .row");
  if (item) { const go = item.go; closeMenu(); return go(); }
  const dot = e.target.closest(".dots button");
  if (dot) return turn([...dots.children].indexOf(dot));
  const id = e.target.closest(".app")?.dataset.id;
  if (id) return folderOf(id) ? openFolder(folderOf(id), !e.detail) : launch(id);
  if (open) { if (!folder.contains(e.target)) closeFolder(); return; }
  if (!e.target.closest(GROUND) && !e.target.closest(".find")) leave();
});
addEventListener("contextmenu", (e) => {
  if (e.target.closest("input")) return;
  e.preventDefault();
  if (drag || e.target.closest(".menu")) return;
  const id = e.target.closest(".app")?.dataset.id, t = apps.get(id);
  if (t) openMenu(t.name, e, [["open", "Open", () => launch(id)], ["pin", "Keep in Dock", () => pin(t)], ...(open ? [["close", "Remove from Folder", () => remove(id)]] : [])]);
  else if (id) openMenu(nameOf(id), e, [["open", "Open", () => openFolder(folderOf(id), true)]]);
  else if (!open) openMenu("App grid", e, [["text", "Sort by Name", sortByName], ["windows", "Show in Window", inWindow]]);
});
addEventListener("pointerover", (e) => {
  const n = e.target.closest?.(".app")?.querySelector(".name");
  if (n) n.parentNode.title = n.scrollWidth > n.clientWidth ? n.textContent : "";
});

/** One page per gesture. A trackpad goes on sending for a second after the fingers are gone: that tail only counts again when it swells. */
let sum = 0, turned = 0, low = 0, calm = 0;
addEventListener("wheel", (e) => {
  if (open && !e.ctrlKey) return;
  e.preventDefault();
  if (typed() || drag || pan || !menu.hidden || e.ctrlKey) return;
  const d = (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) * (e.deltaMode ? 40 : 1), size = Math.abs(d);
  clearTimeout(calm);
  calm = setTimeout(() => { sum = turned = 0; }, 160);
  if (turned) {
    if (e.timeStamp - turned < 300 || size < 30 || size < low * 3) { low = Math.min(low, size); return; }
    turned = sum = 0;
  }
  sum = Math.sign(sum) === -Math.sign(d) ? d : sum + d;
  if (Math.abs(sum) < 40) return;
  turned = e.timeStamp; low = size;
  turn(page + Math.sign(sum));
}, { passive: false });

// ---------- menu ----------
let menuBack = null;
function openMenu(label, e, items) {
  menuBack = document.activeElement;
  menu.ariaLabel = label;
  menu.replaceChildren(...items.map(([ic, text, go]) => { const b = make("button", "row", icon(ic), text); b.setAttribute("role", "menuitem"); b.tabIndex = -1; b.go = go; return b; }));
  menu.hidden = false;
  menu.style.left = clamp(e.clientX, 8, innerWidth - menu.offsetWidth - 8) + "px";
  menu.style.top = clamp(e.clientY, 8, innerHeight - menu.offsetHeight - 8) + "px";
  menu.firstElementChild.focus();
}
function closeMenu(back = true) {
  if (menu.hidden) return;
  menu.hidden = true;
  if (back) (menuBack?.isConnected ? menuBack : field).focus({ preventScroll: true });
}
function menuKeys(e) {
  const items = [...menu.children], i = items.indexOf(document.activeElement);
  if (e.key === "Escape" || e.key === "Tab") closeMenu();
  else if (e.key === "ArrowDown") items[(i + 1) % items.length].focus();
  else if (e.key === "ArrowUp") items[(i - 1 + items.length) % items.length].focus();
  else return;
  e.preventDefault();
}

// ---------- keys ----------
function goTo(ids, i) {
  const t = tile(ids[i]);
  if (!open && Math.floor(i / per()) !== page) turn(Math.floor(i / per()));
  for (const id of ids) tile(id).el.tabIndex = -1;
  t.el.tabIndex = 0;
  t.el.focus({ preventScroll: !open });
}
/** The place an arrow leads to; -1: up and out. */
function step(key, i, n) {
  const { cols } = open ? inn : out, size = open ? Infinity : per(), p = open ? 0 : Math.floor(i / size), first = p ? p * size : 0, k = i - first, col = k % cols, row = Math.floor(k / cols), end = n - 1, single = n <= size;
  switch (key) {
    case "Home": return 0;
    case "End": return end;
    case "ArrowLeft": return col || single ? Math.max(0, i - 1) : p ? first - size + row * cols + cols - 1 : i;
    case "ArrowRight": return single || (col < cols - 1 && i < end) ? Math.min(end, i + 1) : first + size <= end ? Math.min(end, first + size + row * cols) : i;
    case "ArrowUp": return row ? i - cols : -1;
    default: { const last = Math.min(end, first + size - 1); return i + cols <= last ? i + cols : Math.floor((last - first) / cols) > row ? last : i; }
  }
}
function escape() {
  if (drag || pan) return stop();
  if (document.activeElement === nameBox) { nameBox.value = open.name; return folder.focus(); }
  if (open) return closeFolder();
  if (field.value) { field.value = ""; field.focus(); return filter(); }
  leave();
}
addEventListener("keydown", (e) => {
  if (e.isComposing) return;
  if (!menu.hidden) return menuKeys(e);
  if (e.key === "Escape") { e.preventDefault(); return escape(); }
  const here = document.activeElement;
  if (here === nameBox) { if (e.key === "Enter") { e.preventDefault(); rename(); folder.focus(); } return; }
  if (drag) return e.preventDefault();

  if (/^Page(Up|Down)$/.test(e.key) && !open) {
    e.preventDefault();
    const by = e.key === "PageDown" ? 1 : -1, i = list.indexOf(here?.dataset?.id);
    if (page + by < 0 || page + by >= pages()) return;
    return i < 0 ? turn(page + by) : goTo(list, Math.min(list.length - 1, i + by * per()));
  }
  if (here === field) {
    if (e.key === "Enter" && typed()) { e.preventDefault(); launch(list[0]); }
    if (e.key === "ArrowDown" && list.length) { e.preventDefault(); goTo(list, page * per()); }
    return;
  }
  if (/^(Arrow|Home$|End$)/.test(e.key)) {
    const ids = open ? members(open) : list, i = ids.indexOf(here?.dataset?.id);
    if (!ids.length || (i < 0 && here?.closest(".dots"))) return;
    e.preventDefault();
    const to = i < 0 ? (open ? 0 : page * per()) : step(e.key, i, ids.length);
    return to < 0 ? (open ? nameBox : field).focus() : goTo(ids, to);
  }
  // typing anywhere goes to the search field
  if (((e.key.length === 1 && e.key !== " ") || e.key === "Backspace") && !e.ctrlKey && !e.altKey && !e.metaKey) { closeFolder(); field.focus(); }
});
inside.addEventListener("scroll", () => { if (drag) aim(); }, { passive: true });
field.addEventListener("input", filter);
nameBox.addEventListener("change", rename);

// ---------- the wallpaper ----------
const LIN = Float32Array.from({ length: 256 }, (_, v) => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4);
const GAMMA = Float32Array.from({ length: 4097 }, (_, v) => 255 * ((v /= 4096) <= .0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - .055));
// White names need 4.5:1, and the frosted plates of field and folders make the ground a little lighter still.
const ENOUGH = 7, BRIGHTEST = 1.05 / ENOUGH - .05;
const opaque = ["(prefers-reduced-transparency: reduce)", "(prefers-contrast: more)", "(forced-colors: active)"].map((q) => matchMedia(q));
let theme = null;                       // what dress() found: settings() and look()
let wall = null, paper, asked = 0;      // the picture, and look.wallpaper when it was fetched
let hung = "";

/** The veil, for brightness: up to half of the limit nothing changes, above it bends so that `most`, the farthest there is, lands on the limit. */
function bend(most, limit) {
  const knee = limit / 2;
  if (most <= limit) return (v) => v;
  const r = 1 / (1 / (limit - knee) - 1 / (most - knee));
  return (v) => (v <= knee ? v : knee + (v - knee) / (1 + (v - knee) / r));
}
/** The wallpaper, small and soft, its brightness, and how that has to change for white names. */
function read(w, h) {
  const m = 30, k = Math.max((w + 2 * m) / wall.width, (h + 2 * m) / wall.height), iw = wall.width * k, ih = wall.height * k;
  const x = new OffscreenCanvas(w, h).getContext("2d", { willReadFrequently: true });
  x.filter = "blur(9px)";
  x.drawImage(wall, (w - iw) / 2, (h - ih) / 2, iw, ih);
  const image = x.getImageData(0, 0, w, h), px = image.data, light = new Float32Array(w * h);
  let hi = 0;
  for (let i = 0; i < light.length; i++) { const v = light[i] = .2126 * LIN[px[i * 4]] + .7152 * LIN[px[i * 4 + 1]] + .0722 * LIN[px[i * 4 + 2]]; hi = Math.max(hi, v); }
  return { image, light, down: bend(hi, BRIGHTEST) };
}
/** Gives every pixel the brightness `f` asks for and keeps its colour. A function of its own with plain numbers: it runs over 200 000 pixels at once. */
function tint(px, light, f) {
  let mr = 0, mg = 0, mb = 0;                             // the picture's average colour; dark, rich parts count as much as pale ones
  for (let i = 0; i < light.length; i += 13) { const at = i * 4, v = light[i] + .02; mr += LIN[px[at]] / v; mg += LIN[px[at + 1]] / v; mb += LIN[px[at + 2]] / v; }
  const sum = Math.max(1e-4, .2126 * mr + .7152 * mg + .0722 * mb);
  mr /= sum; mg /= sum; mb /= sum;
  const out = (v, noise) => Math.floor(GAMMA[Math.round(Math.max(0, Math.min(1, v)) * 4096)] + noise);
  for (let i = 0; i < light.length; i++) {
    const at = i * 4, l = light[i], want = f(l), sure = Math.min(1, l / .03);
    // The colour of a nearly black spot is mostly chance: made bright it would shout, so it fades to grey.
    const r = l + (LIN[px[at]] - l) * sure, g = l + (LIN[px[at + 1]] - l) * sure, b = l + (LIN[px[at + 2]] - l) * sure;
    // Stronger or weaker light on the same colour keeps it rich; white is only added when a channel is full.
    const k = Math.min(want / Math.max(l, 1e-4), 1 / Math.max(r, g, b, 1e-4));
    let m = k;
    if (k < 1) {
      // Pale colours turn to mud when they are darkened. The more light is taken, the more they get of their own colour and of the picture's; the brightness stays.
      const gap = want - Math.min(r, g, b) * k, more = gap > 1e-4 ? Math.min(1 + .9 * (1 - k), Math.max(1, .92 * want / gap)) : 1, lend = .6 * (1 - k) * (1 - k);
      const add = want * (1 - more) * (1 - lend);
      m = k * more * (1 - lend);
      const noise = Math.random(), of = want * lend;      // noise instead of rounding: no bands in the soft parts
      px[at] = out(r * m + add + mr * of, noise); px[at + 1] = out(g * m + add + mg * of, noise); px[at + 2] = out(b * m + add + mb * of, noise);
      continue;
    }
    const rest = 1 - l * k, white = rest > 1e-4 ? Math.max(0, Math.min(1, (want - l * k) / rest)) : 0, noise = Math.random();
    m = k * (1 - white);
    px[at] = out(r * m + white, noise); px[at + 1] = out(g * m + white, noise); px[at + 2] = out(b * m + white, noise);
  }
}
/** White ink on the dimmed wallpaper; on a plain ground the ink of the theme. Drawn once, so that sliding costs nothing. */
function hang() {
  const s = theme?.settings(), dark = theme?.look().dark ?? true, own = s && s.theme !== "auto" ? s.theme : "";
  const bare = !wall || s?.skin === "solid" || opaque.some((q) => q.matches), w = Math.ceil(innerWidth / 3), h = Math.ceil(innerHeight / 3);
  root.dataset.theme = bare ? own || (dark ? "dark" : "light") : "dark";
  root.toggleAttribute("data-bare", bare);
  relight();
  const key = bare ? "" : [w, h, asked].join();
  if (key === hung) return;
  hung = key;
  if (bare) return;
  const { image, light, down } = read(w, h), c = $("wall");
  tint(image.data, light, down);
  c.width = w; c.height = h;
  c.getContext("2d").putImageData(image, 0, 0);
}
/** The old picture stays up until the new one is here. When none comes the page stands on its plain ground, and the next opening asks again. */
async function fetchWall() {
  const mine = ++asked, number = theme?.look().wallpaper;
  try {
    const answer = await fetch(wallpaperUrl() + (live ? `&v=${Date.now()}` : ""));
    if (!answer.ok) throw new Error("no wallpaper");
    const img = await createImageBitmap(await answer.blob());
    if (mine !== asked) return img.close();
    wall?.close(); wall = img; paper = number;
  } catch (e) { console.warn("wallpaper", e); }
  if (mine === asked) hang();
}
const follow = () => { hang(); if (!wall || theme?.look().wallpaper !== paper) fetchWall(); };

// ---------- start ----------
function reset() {
  stop();
  closeMenu(false);
  closeFolder();
  field.value = "";
  filter();
  field.focus();
}
let worn = null;
const wear = () => { worn ??= dress().then((d) => { theme = d; freshen(); follow(); }).catch(() => { worn = null; }); };  // the grid works without it, and the next opening tries again

paint();
new ResizeObserver(() => { measure(); hang(); }).observe(stage);
fetchWall();
on("look-changed", () => { follow(); freshen(); });   // tinted icons follow the colour of the wallpaper
let style = null;
function freshen() {
  const now = iconUrl("", sharp(out.size));   // its number changes with the icon style, the pack and the user's own pictures
  if (now === style) return;
  style = now;
  for (const t of [...apps.values(), ...boxes.values()]) { t.pic.classList.remove("none"); t.pic.replaceChildren(); }
  render();
}
on("settings-changed", () => { hang(); freshen(); });
for (const q of opaque) q.addEventListener("change", hang);
on("launchpad-open", () => {
  for (const t of apps.values()) t.again();
  reset(); follow(); wear(); load();
  if (!still()) main.animate({ opacity: [0, 1], transform: ["scale(1.03)", "none"] }, { duration: 160, easing: "cubic-bezier(.2, .8, .2, 1)" });
});
field.focus();
wear();
worn.then(load);                          // the address of an icon needs the settings

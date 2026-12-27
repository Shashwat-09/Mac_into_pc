// The panel window: one glass sheet, several views. Each view is a module in panel/ with one default export:
//   async (ctx) => ({ node, width?, loose?, menu?, events?: { "status-changed": fn, ... }, stop?: fn, keys?: fn(e) -> true when handled,
//                     outside?: fn(e) -> true when a press beside all glass was for the view })
// loose: every .cell in node is its own piece of glass (Control Center, notifications). menu: a menu, with small corners.
// ctx: { view, from, style, settings, room, go(view), again(), draw(), move() } - from: the view that led here inside the open sheet, else null;
// style: that of the control center; draw: cells came or went; move: they only moved (scrolling).
// go shows another view in the same sheet and gives the focus back to the piece that led away from it, again builds this one anew and keeps scroll and focus. beside(node, w, h) lays something at the
// left of the sheet, in the same window: the gallery of the Control Center. beside(null) takes it away.
import { sideKeys } from "./sidekeys.js";
import { keepDressing, live } from "./bridge.js";
import { mockGlass, popup } from "./popup.js";
import { close, el, hush, quiet, KEEP, listen } from "./panel/parts.js";
import control from "./panel/control.js";
import sound from "./panel/sound.js";
import today from "./panel/today.js";
import weather from "./panel/weather.js";
import logo from "./panel/menu.js";
import app from "./panel/app.js";
import tray from "./panel/tray.js";
import notes from "./panel/notes.js";
import menus from "./panel/menus.js";

const VIEWS = { control, sound, today, weather, logo, app, tray, notes, file: menus, edit: menus, view: menus, go: menus, window: menus, help: menus };
// First guess of the width; same as in windows_ui.rs, else 352. A view may say its own width.
const WIDTH = { logo: 244, file: 244, edit: 244, view: 244, go: 244, window: 446, help: 244, tray: 280, app: 280, notes: 344 };
/** These four wear the clothes of the control center: see panel/controls/. */
const STYLED = new Set(["control", "sound", "today", "weather"]);
/** These hang at the right: see hang in popup.js. */
const hangs = () => STYLED.has(root.dataset.view) || root.dataset.view === "tray";
const EVENTS = ["status-changed", "front-changed", "windows-changed", "tray-changed", "weather-changed", "settings-changed", "notes-changed", "dnd-changed"];

const html = document.documentElement, sheet = document.getElementById("sheet"), root = document.getElementById("view");
html.dataset.theme ??= "dark"; html.dataset.skin ??= "glass"; // until dress() gets through
let name = null, now = null, turn = 0, width = 352, room = innerHeight - 50;
let missed = new Map();                             // what happened while a view was loading: it may have asked just before
const dressed = keepDressing();
let dress = null; dressed.then((d) => { dress = d; });
// The first sheet must not begin with the signs of another font.
const lettered = Promise.all(["16px Symbols", "500 13px Inter", "600 13px Inter"].map((f) => document.fonts.load(f))).catch(() => {});
const styleNow = () => dress?.settings()?.control_style ?? "mac";
/** The Control Center of the Mac and what opens in it: white words on clear glass, whatever the theme. */
const isClear = () => sheet.dataset.style === "mac" && (root.dataset.view === "control" || root.dataset.view === "sound");
/** Between the sheet and what lies beside it. */
const BESIDE = 31;
let side = null, sideW = 0, sideH = 0;
// Aurora is the light one, unless the user asked for dark. A menu lies over words: it is calmer than a sheet.
const pop = popup(sheet, { width: () => width + sideW, height: () => sideH, dressed, outside: (e) => now?.outside?.(e) ?? false, clear: isClear, hang: hangs, tone: () => isClear() ? "dark!" : sheet.dataset.style === "aurora" ? "light" : "auto",
  radius: () => sheet.classList.contains("menu") ? 12 : 28, cover: () => sheet.classList.contains("menu") ? .12 : 0 });

/** The window first grows to the left while the sheet keeps its place at the right, then the node comes. */
async function beside(node, w = 0, h = 0) {
  side?.remove(); side = node; sideW = node ? w + BESIDE : 0; sideH = h;
  if (node) { sheet.classList.add("right"); node.classList.add("beside"); node.style.width = w + "px"; node.style.height = h + "px"; node.style.right = `calc(100% + ${BESIDE}px)`; }
  await pop.fit();
  if (side !== node) return;
  if (node) sheet.append(node);
  else if (live) { // small again: now its left edge is where it was
    if (innerWidth > width + 62) await new Promise((r) => { addEventListener("resize", r, { once: true }); setTimeout(r, 400); });
    if (!side) sheet.classList.remove("right");
  }
}
function alone() { if (!side) return; side.remove(); side = null; sideW = sideH = 0; if (live) sheet.classList.remove("right"); }

/** Before a rebuild of the same view: scroll and keyboard focus, so they survive it. Rows carry data-key. */
function remember() {
  const a = document.activeElement, keys = [...root.querySelectorAll("[data-key]")];
  return { top: root.scrollTop, list: root.querySelector(".scroll")?.scrollTop ?? 0, key: root.contains(a) ? a.dataset.key : null, index: keys.indexOf(a) };
}
function restore(k) {
  const keys = [...root.querySelectorAll("[data-key]")], list = root.querySelector(".scroll");
  if (k.key) (root.querySelector(`[data-key="${CSS.escape(k.key)}"]`) ?? keys[Math.min(k.index, keys.length - 1)])?.focus({ preventScroll: true });
  root.scrollTop = k.top; if (list) list.scrollTop = k.list;
}

/** The button of a piece that opened another view, to find it again in the pieces that are made anew: { view, piece, at }. */
let opener = null;
function leaving() {
  const a = document.activeElement, c = a?.closest?.(".spot");
  if (c && root.contains(c)) opener = { view: name, piece: c.dataset.name, at: [...c.querySelectorAll("button")].indexOf(a) };
}
const returned = (view) => opener?.view === view ? root.querySelectorAll(`.spot[data-name="${opener.piece}"] button`)[opener.at] : null;

let coming = null;
/** o: what the app says about this opening; without it the view changes inside the open sheet. */
async function show(view, o = null, again = false) {
  if (o) { leave(); pop.blank(); }                 // an old view that still hears events must not overtake the new one
  const mine = ++turn, keep = again ? remember() : null, from = o ? null : again ? now?.from ?? null : name;
  if (o) opener = null; else if (!again) leaving();
  coming = { view, o };                            // until it is there
  missed = new Map();
  if (!dress) await Promise.race([Promise.all([dressed, lettered]), new Promise((r) => setTimeout(r, 800))]);
  if (mine !== turn) return;
  const style = styleNow();
  coming.style = style;
  let made;
  try { made = await VIEWS[view]({ view, from, style, settings: dress?.settings(), room: o?.room ?? room, draw: () => pop.draw(), move: () => pop.move(), beside, dark: () => dress?.look()?.dark ?? true, go: (v) => show(v), again: () => { if (name === view) show(view, null, true); } }); }
  catch (e) { console.error(view, e); made = { node: el("p", { class: "none" }, "This panel could not be shown. Close it and try again.") }; }
  if (mine !== turn) { made.stop?.(); return; }
  coming = null;
  now?.stop?.(); alone(); if (!again) hush();
  [now, name, width] = [made, view, made.width ?? WIDTH[view] ?? 352];
  if (o?.room) room = o.room;
  root.dataset.view = view; made.style = style; made.from = from;
  if (STYLED.has(view)) sheet.dataset.style = style; else delete sheet.dataset.style;
  sheet.style.width = width + "px";                // at once: the window follows a moment later
  sheet.classList.toggle("right", !live && isClear()); // the sample browser does not grow: there is room at the left from the start
  sheet.classList.toggle("loose", !!made.loose); sheet.classList.toggle("menu", !!made.menu);
  root.replaceChildren(made.node); root.inert = false;
  inner.disconnect(); fits(); if (made.loose) inner.observe(made.node);
  if (keep) restore(keep); else if (!o) (returned(view) ?? root.querySelector('[aria-selected="true"], .top .round, button'))?.focus({ focusVisible: false });
  if (o) pop.show(o); else pop.draw();
  const late = missed; missed = new Map();
  for (const [n, v] of late) if (now === made) made.events?.[n]?.(v);
}
// Loose pieces: their glass has to follow when the list is scrolled, or grows while the sheet is already as high as it may be.
const inner = new ResizeObserver(() => { fits(); pop.draw(); });
const fits = () => sheet.classList.toggle("overlong", !!now?.loose && now.node.offsetHeight > room);
root.addEventListener("scroll", () => { if (now?.loose) pop.move(); }, { passive: true });
/** What is still painted while the sheet fades or the next view loads takes no key and no click: it may be "Shut down". */
function deaden() { root.inert = true; if (root.contains(document.activeElement)) document.activeElement.blur(); }
function leave() { deaden(); if (side) side.inert = true; now?.stop?.(); now = name = null; }
function hide() { ++turn; coming = null; leave(); pop.hide(); hush(); }

document.addEventListener("keydown", (e) => {
  if (now?.keys?.(e)) { e.preventDefault(); return; }
  // What a piece of the mac style opened goes back to the pieces, as its sheets do.
  if (name !== "control" && now?.from === "control" && now.style === "mac" && (e.key === "Escape" || e.key === "Backspace" && !e.target.matches("input"))) { e.preventDefault(); show("control"); return; }
  if (e.key === "Escape") { e.preventDefault(); close(); return; }
  if (e.key === "Enter" && e.repeat) { e.preventDefault(); return; } // a held key must not answer the question it opened
  // Up and down through rows, for menus and lists.
  const rows = [...root.querySelectorAll("[data-row]")].filter((r) => r.offsetParent);
  if (e.defaultPrevented || document.activeElement?.matches("input, .slider")) return;
  const i = rows.indexOf(document.activeElement);
  if (STYLED.has(name) && i < 0) { if (roam(e.key)) e.preventDefault(); return; }
  if (!rows.length) return;
  const to = { ArrowDown: (i + 1) % rows.length, ArrowUp: (i <= 0 ? rows.length : i) - 1, Home: 0, End: rows.length - 1 }[e.key];
  if (to != null) { e.preventDefault(); rows[to].focus(); }
});
/** The arrow keys go to the nearest control on that side. Sliders keep them for their value; Tab leads on. */
function roam(key) {
  const [dx, dy] = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[key] ?? [0, 0];
  if (!dx && !dy) return false;
  const all = [...root.querySelectorAll('button:not(:disabled, .minus), [tabindex="0"], input')].filter((n) => n.offsetParent && !n.closest("[inert]")), a = document.activeElement;
  if (!root.contains(a)) { all[0]?.focus(); return !!all.length; }
  const mid = (n) => { const r = n.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, r]; }, [ax, ay, ar] = mid(a);
  let best = null, least = Infinity;
  for (const n of all) {
    if (n === a) continue;
    const [x, y, r] = mid(n), ahead = dx ? dx * (x - ax) : dy * (y - ay);
    // Beside it in that direction: what overlaps on the other axis is straight ahead.
    const gap = dx ? Math.max(0, r.top - ar.bottom, ar.top - r.bottom) : Math.max(0, r.left - ar.right, ar.left - r.right), off = gap + Math.abs(dx ? y - ay : x - ax) * .3;
    if (ahead <= 2) continue;
    const far = ahead + off * 3 + (gap > 0 ? 200 : 0);
    if (far < least) [least, best] = [far, n];
  }
  best?.focus();
  return true;
}
document.addEventListener("contextmenu", (e) => { if (!e.target.closest("input")) e.preventDefault(); });
// The side button of the mouse is the button Back of the page that is open, when it has one.
sideKeys((d) => { if (d < 0) [...document.querySelectorAll('[aria-label^="Back"], [data-key="back"]')].find((b) => b.checkVisibility())?.click(); });

let heard = 0;
const opened = (o) => { heard++; if (o?.view && VIEWS[o.view]) show(o.view, o); else hide(); };
const hearing = listen("panel-view", opened);
for (const n of EVENTS) listen(n, (v) => {
  // Another style was chosen while the control center is open: it changes its clothes at once.
  if (n === "settings-changed" && v?.control_style) {
    // One that still loads was made for the old style: once more, with what this opening brought.
    if (coming) { if (coming.style && STYLED.has(coming.view) && v.control_style !== coming.style) show(coming.view, coming.o); else missed.set(n, v); return; }
    if (now && STYLED.has(name) && v.control_style !== now.style) { show(name); return; }
  }
  missed.set(n, v); now?.events?.[n]?.(v);
});
// Opened before this page could hear it: ask once, unless an event came first.
if (live) hearing.then(() => quiet("panel_current")).then((o) => { if (!heard && o !== KEEP && o?.view) opened(o); });
else mockGlass(sheet).then((glass) => show(new URLSearchParams(location.search).get("view") ?? "control", { glass, room: innerHeight - 50 }));

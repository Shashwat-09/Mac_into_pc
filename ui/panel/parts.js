// Building blocks and safe calls for all panel views.
import { call, on } from "../bridge.js";
import { glyph } from "../icons.js";

/** el("button", { class: "row", onclick }, child, "text"): attributes, handlers and children in one go. */
export function el(tag, props = {}, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k.startsWith("on")) n.addEventListener(k.slice(2), v);
    else if (v === true) n.setAttribute(k, "");
    else if (v !== false && v != null) n.setAttribute(k, v);
  }
  n.append(...kids);
  return n;
}
export const ic = (name) => el("i", { class: "ic ic-" + name, "aria-hidden": "true" }, glyph(name));
export const setText = (n, s) => { if (n.textContent !== s) n.textContent = s; };
export const setName = (n, s) => { setText(n, s); n.title = s; };

// ---------- calls that cannot go unhandled ----------
export const KEEP = Symbol("keep"); // a background read failed: keep what is shown, the next event tries again
export const invoke = (name, args) => { try { return Promise.resolve(call(name, args)); } catch (e) { return Promise.reject(e); } };
export const quiet = (name, args) => invoke(name, args).catch(() => KEEP);
export const listen = (name, fn) => { try { return Promise.resolve(on(name, fn)).catch(() => {}); } catch { return Promise.resolve(); /* no events: the panel shows what it has */ } };
export const why = (e, fallback) => typeof e === "string" && e.trim() && e.length <= 90 ? e : fallback;
export const close = () => quiet("close_me");

const NOTE_MS = 6000;
let note = null, noteTimer = 0;
/** One plain sentence right under the thing that did not work, for 6 s. `act` names the action: its next success removes the sentence at once. */
export function say(anchor, text, act = "", { ms = NOTE_MS, scroll = true } = {}) {
  hush();
  // A bank is a line of glass pieces of fixed size: the sentence becomes a piece of its own below it.
  const bank = anchor.closest(".bank"), spot = bank ?? anchor.closest(".row, .two, .dials, .slider, .group") ?? anchor;
  if (!spot.isConnected || ms <= 0) return;
  note = el("p", { class: bank ? "oops cell" : "oops", role: "alert", "data-for": anchor.dataset.key ?? "", "data-act": act }, text);
  note.until = performance.now() + ms;
  spot.after(note); // the panel follows through the ResizeObserver
  if (scroll) note.scrollIntoView({ block: "nearest" });
  noteTimer = setTimeout(hush, ms);
}
export function hush(act) { if (act && note?.dataset.act !== act) return; clearTimeout(noteTimer); note?.remove(); note = null; }
/** Something the user asked for. True when it worked; else the sentence, in Rust's words when they are short. */
export async function act(anchor, fallback, name, args) {
  const key = name + JSON.stringify(args ?? {});
  try { await invoke(name, args); hush(key); return true; } catch (e) { say(anchor, why(e, fallback), key); return false; }
}

/** Moves these pictures by less than a pixel, so that each of them stands on whole pixels of the screen and stays sharp: at 125% and 150%
 *  the rows above them end between two pixels. The sheet may just be growing out of its upper right corner. */
export function sharpen(node, pictures) {
  const sheet = node.closest(".sheet"), s = sheet?.getBoundingClientRect(), d = devicePixelRatio;
  if (!s?.width) return;
  const k = sheet.offsetWidth / s.width, all = [...node.querySelectorAll(pictures)];
  const by = all.map((n) => {
    const r = n.getBoundingClientRect(), x = (s.right - (s.right - r.left) * k) * d - (n.byX ?? 0), y = (s.top + (r.top - s.top) * k) * d - (n.byY ?? 0);
    return [Math.round(x) - x, Math.round(y) - y];
  });
  all.forEach((n, i) => { [n.byX, n.byY] = by[i]; n.style.left = by[i][0] / d + "px"; n.style.top = by[i][1] / d + "px"; });
}
/** The size of such a picture in css px: a whole number of pixels of the screen. */
export const snap = (css) => Math.round(css * devicePixelRatio) / devicePixelRatio;

// ---------- shared pieces ----------
/** How wide the control center is in each of its four styles. "mac" is loose pieces, the others are one sheet. */
const WIDE = { mac: 292, horizon: 360, aurora: 316, deck: 316 };
export const clothes = (ctx) => ({ loose: ctx.style === "mac", width: WIDE[ctx.style] ?? 352 });
/** A thing that stands by itself: its own glass in the mac style, a faint field on a sheet. */
export const box = (ctx) => ctx.style === "mac" ? "cell" : "group";
export const degrees = (ctx, c) => `${Math.round(ctx.settings?.fahrenheit ? c * 1.8 + 32 : c)}°`;

/** A click that runs a command and closes the panel when it worked. */
export const does = (fallback, name, args) => async (e) => { if (await act(e.currentTarget, fallback, name, args)) close(); };
export const openSettings = does("Settings could not open.", "open_window", { name: "settings" });
/** Notifications open in this same window, at the right edge of the screen: nothing to close. */
export const openNotes = (e) => { act(e.currentTarget, "The notifications could not open.", "open_panel", { view: "notes", x: 99999 }); };
/** A small round button that has only a sign. */
export const button = (icon, label, onclick, props) => el("button", { class: "round s", "aria-label": label, title: label, onclick, ...props }, ic(icon));

/** The head of a sheet: its views at the left, round buttons at the right. Horizon has two views with signs, Aurora three. */
export function tabs(ctx, now) {
  const signs = ctx.style === "horizon";
  const tab = (view, label, icon) => el("button", { class: "tab", role: "tab", "aria-selected": String(view === now), tabindex: view === now ? "0" : "-1", onclick: () => view !== now && ctx.go(view) }, ...(signs ? [ic(icon)] : []), label);
  const list = el("div", { class: "tabs", role: "tablist" }, tab("control", "Controls", "toggles"), tab("today", "Today", "calendar"), ...(signs ? [] : [tab("weather", "Weather")]));
  list.addEventListener("keydown", (e) => {
    const all = [...list.children], i = all.indexOf(document.activeElement), to = { ArrowRight: i + 1, ArrowLeft: i - 1 }[e.key];
    if (to != null && all[to]) { e.preventDefault(); all[to].focus(); }
  });
  return el("header", { class: "top" }, list, el("div", { class: "tools" }, ...(signs ? [] : [button("speaker", "Sound", () => ctx.go("sound"))]), button("bell", "Notifications", openNotes), button("settings", "Mac_into_pc Settings", openSettings)));
}
/** The header of a page inside a view: back, and a title. */
export const back = (ctx, view, title) => el("header", { class: "top sub" + (ctx.style === "mac" ? " cell" : "") }, el("button", { class: "round s", "aria-label": "Back", title: "Back", onclick: () => ctx.go(view) }, ic("back")), el("h1", { class: "head cut" }, title));
/** Today and Weather: tabs where the style has them, else the way back. */
export const top = (ctx, now, title) => ctx.style === "aurora" || ctx.style === "horizon" && now !== "weather" ? tabs(ctx, now) : back(ctx, ctx.style === "horizon" ? "today" : "control", title);

/** What the volume and the brightness look like in each style: options for slider(). */
export const bar = (ctx, low, high, plain) => ({ mac: { low, high: high === "volume2" ? "volume" : high }, horizon: { low: plain, look: "marks" }, aurora: { low: plain, look: "fill", end: "right" }, deck: { low: plain, look: "fill", upright: true } })[ctx.style] ?? { low: plain };

const MARKS = 41, STEP_MS = 60;
/** A slider that does not know what it moves. change(value, dragging) at most every 60 ms and once more at the end; it must not fail.
 *  icon or low: the sign at the left, high: one at the right. thin: no signs. look: "line", "marks" (a ruler) or "fill" (a thick bar
 *  that has its sign, its number and the sign `end` inside). upright: it fills from below.
 *  Returns { node, low, set(value), icon(name), get value, get dragging }. */
export function slider({ label, icon, low = icon, high = null, thin = false, look = "line", end = null, upright = false, change }) {
  let value = 0, unsent = null, last = -Infinity, timer = 0, dragging = false;
  const signs = [], numbers = [], hide = { "aria-hidden": "true" };
  const sign = () => { const n = ic(low); signs.push(n); return n; }, number = () => { const n = el("span", { class: "num", ...hide }); numbers.push(n); return n; };
  const marks = look === "marks" ? Array.from({ length: MARKS }, () => el("i")) : [];
  const line = look === "fill" ? null : el("span", { class: marks.length ? "marks" : "line", ...hide }, ...marks);
  // The filled part is the same picture in other colours, cut off at the value: so the number can be read across the edge.
  const layer = (cls) => el("span", { class: cls, ...hide }, sign(), number(), ...(end ? [ic(end)] : []));
  const inside = look === "fill" ? [layer("layer"), layer("layer full")] : [...(thin ? [] : [sign()]), line, ...(marks.length ? [number()] : high ? [ic(high)] : [])];
  const node = el("div", { class: "slider" + (look === "line" ? "" : " " + look) + (thin ? " thin" : "") + (upright ? " upright" : ""), role: "slider", tabindex: "0", "aria-label": label, "aria-valuemin": "0", "aria-valuemax": "100", "aria-orientation": upright && "vertical" }, ...inside);
  const paint = (n) => {
    value = n; node.style.setProperty("--p", n + "%"); node.setAttribute("aria-valuenow", n); node.setAttribute("aria-valuetext", n + "%");
    for (const t of numbers) setText(t, n + "%");
    marks.forEach((m, i) => m.classList.toggle("lit", n > 0 && i <= Math.round(n / 100 * (MARKS - 1))));
  };
  const flush = () => { clearTimeout(timer); timer = 0; if (unsent !== null) { const v = unsent; unsent = null; last = performance.now(); change(v, dragging); } };
  const soon = () => { const wait = STEP_MS - (performance.now() - last); if (wait <= 0) flush(); else timer ||= setTimeout(flush, wait); };
  const move = (n) => {
    n = Math.max(0, Math.min(100, Math.round(n)));
    if (n === value) return;
    paint(n); unsent = n; soon();
  };
  const at = (e) => { const r = (line ?? node).getBoundingClientRect(); return (upright ? (r.bottom - e.clientY) / r.height : (e.clientX - r.left) / r.width) * 100; };
  const drop = () => { if (!dragging) return; dragging = false; node.classList.remove("held"); unsent = value; soon(); };
  node.addEventListener("pointerdown", (e) => { if (e.button !== 0) return; dragging = true; node.classList.add("held"); try { node.setPointerCapture(e.pointerId); } catch { /* the pointer is already gone */ } move(at(e)); });
  node.addEventListener("pointermove", (e) => { if (dragging) move(at(e)); });
  for (const t of ["pointerup", "pointercancel", "lostpointercapture"]) node.addEventListener(t, drop);
  node.addEventListener("wheel", (e) => { e.preventDefault(); move(value - Math.sign(e.deltaY) * 2); }, { passive: false });
  const steps = { ArrowRight: 2, ArrowUp: 2, ArrowLeft: -2, ArrowDown: -2, PageUp: 10, PageDown: -10, Home: -100, End: 100 };
  node.addEventListener("keydown", (e) => { if (steps[e.key]) { e.preventDefault(); move(value + steps[e.key]); } });
  paint(0);
  return { node, low, set: (v) => { if (v !== value) paint(v); }, icon: (n) => signs.forEach((i) => setText(i, glyph(n))), get value() { return value; }, get dragging() { return dragging; } };
}

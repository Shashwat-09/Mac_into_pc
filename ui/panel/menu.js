// The main menu, under the logo: this PC, settings, recent files, power, Mac_into_pc itself. What ends something asks first, in a
// sheet of its own in the middle of the screen (`menu_ask`). Also what all menus share.
import { live, samples, thumbUrl } from "../bridge.js";
import { glyph } from "../icons.js";
import { act, close, el, ic, KEEP, listen, quiet } from "./parts.js";

// A slow command must not close a panel that was closed and opened again meanwhile.
let opening = 0;
listen("panel-view", () => { opening++; });
export const sameOpening = () => { const mine = opening; return () => mine === opening; };
/** A handler that runs a command and closes the panel when it worked. */
export const then = (fallback, name, args) => async (b) => { const same = sameOpening(); if (await act(b, fallback, name, args) && same()) close(); };
export const rule = () => el("div", { class: "rule", role: "separator" });
/** A small grey head over some lines. */
export const head = (text) => el("div", { class: "cap", role: "presentation" }, text);

// ---------- signs that the font does not have ----------
const svg = (tag, props, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
const LINES = {
  laptop: ["M4.6 3.4h8.8a1.2 1.2 0 0 1 1.2 1.2v6.6H3.4V4.6a1.2 1.2 0 0 1 1.2-1.2ZM1.4 13h15.2"],
  cog: ["M9 3.6a4.4 4.4 0 1 0 0 8.8A4.4 4.4 0 0 0 9 3.6ZM9 6.8a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4ZM10.2 8h3.2M8.4 7 6.8 4.2M8.4 9l-1.6 2.8", "M9 2.1v.7M9 13.2v.7M3.1 8h.7M14.2 8h.7M4.8 3.8l.5.5M12.7 11.7l.5.5M4.8 12.2l.5-.5M12.7 4.3l.5-.5"],
  house: ["M2.6 8.2 9 2.6l6.4 5.6M4.5 6.9v6.5h9V6.9M7.5 13.4V9.5h3v3.9"],
  people: ["M6 3.6a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8ZM12.4 3.6a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8ZM1.8 12.6c.2-2.2 1.8-3.4 4.2-3.4s4 1.2 4.2 3.4ZM12.2 9.2c2.3 0 3.8 1.2 4 3.4h-3.6"],
};
const lines = (name) => svg("svg", { viewBox: "0 0 18 16", fill: "none", stroke: "currentColor", "stroke-width": 1.25, "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, ...LINES[name].map((d) => svg("path", { d })));
/** A small screen with windows in it: [x, y, width, height] from 0 to 1 each. */
export const screen = (...wins) => svg("svg", { viewBox: "0 0 18 16", "aria-hidden": "true" }, svg("rect", { x: 1.6, y: 1.9, width: 14.8, height: 12.2, rx: 2.4, fill: "none", stroke: "currentColor", "stroke-width": 1.25 }),
  ...wins.map(([x, y, w, h]) => svg("rect", { x: 3.7 + 10.6 * x, y: 4 + 8 * y, width: 10.6 * w, height: 8 * h, rx: .8, fill: "currentColor" })));

const SUBS = new WeakMap(); // a line -> the lines of the menu that opens beside it
/** One line of a menu. icon: a name or a code of icons.js or of LINES, a picture, or "": most lines have none, as on the Mac.
 *  off: it is there but can do nothing now. on: true or false for a line that is a switch. sub: lines of a second menu beside it. */
export function item(label, icon, run, hint = "", { off = false, on = null, key = label, sub = null } = {}) {
  const sign = !icon ? null : icon instanceof Node ? icon : LINES[icon] ? lines(icon) : ic(icon);
  const tick = on === null ? null : el("i", { class: "ic tick", "aria-hidden": "true" }, on ? glyph("check") : "");
  const end = sub ? ic("right") : hint;
  const row = el("button", { class: "row", role: on === null ? "menuitem" : "menuitemcheckbox", "aria-checked": on === null ? null : String(on), "aria-disabled": off && "true", tabindex: "-1", "data-row": !off, "data-key": key, title: label.length > 40 && label,
    onclick: (e) => { if (!off && !sub && !(e.detail > 1)) run(e.currentTarget); } }, ...[tick, sign].filter(Boolean), el("span", { class: "cut" }, label), ...(end ? [el("span", { class: "end" }, end)] : []));
  if (sub) SUBS.set(row, sub);
  return row;
}

/** Before Start in the welcome these do not run yet. A safe run has no welcome. */
export const waits = (settings) => settings?.welcomed === false;
/** A window of our own Finder: it is told what to do in words, no keys are pressed. */
export const isOurs = (w) => w?.aumid === "MacIntoPc.Finder";
/** Our settings: a window with little to do in it. */
export const isSettings = (w) => w?.aumid === "MacIntoPc.Settings";
/** Our Finder, Explorer and the bare desktop are the Finder. */
export const isFinder = (w) => !w || isOurs(w) || /(^|[\\/])explorer\.exe$/i.test(w.exe ?? "");
export const nameOf = (w) => isFinder(w) ? "Finder" : w.app_name || w.title || "App";

// For pictures of the menus: ?front=finder, explorer, settings, notes or desktop.
if (!live) {
  const own = (hwnd, title, id, app_name, exe, focused = false) => ({ hwnd, title, exe, aumid: id, app_name, target: exe, minimized: false, maximized: false, focused });
  const some = { finder: [own(21, "Downloads", "MacIntoPc.Finder", "Finder", "C:\\Apps\\Mac_into_pc.exe", true), own(22, "Drawings", "MacIntoPc.Finder", "Finder", "C:\\Apps\\Mac_into_pc.exe")],
    notes: [own(25, "Shopping", "", "Notes", "C:\\Apps\\Code.exe", true), own(26, "Terminal", "", "Terminal", "C:\\Apps\\Terminal.exe")],
    explorer: [own(23, "Downloads", "", "File Explorer", "C:\\Windows\\explorer.exe", true)], settings: [own(24, "System Settings", "MacIntoPc.Settings", "System Settings", "C:\\Apps\\Mac_into_pc.exe", true)], desktop: [] }[new URLSearchParams(location.search).get("front")];
  if (some) { samples.front = () => some[0] ?? null; samples.windows = () => some; }
  samples.account ??= () => ({ name: "Sam", picture: null });
  samples.force_key ??= () => true;
  samples.folder_list ??= () => ({ items: ["Lease draft v4.pdf", "Quarterly notes.docx", "prices.csv", "IMG_2041.jpg", "Site plan, revision C.pdf"].map((name, i) => ({ name, path: `C:\\Users\\me\\${["Documents", "Downloads"][i % 2]}\\${name}`, is_dir: false })) });
}

/** Left and right go to the menu beside this one. The menu bar knows where that is. */
export function neighbour(e) {
  const what = { ArrowRight: "next", ArrowLeft: "previous" }[e.key];
  if (!what || document.activeElement?.matches(".slider, input")) return false;
  quiet("menu_do", { what });
  return true;
}

const LEAST = 120, MOST = 420, AIR = 47, TIGHT = 20;
/** The words of all lines stand in one column, the shortcuts in another: as wide as the longest of each. wide: as on the Mac, if that is enough. */
function widthOf(node, wide) {
  const box = el("div", { class: "menu measure" }, node);
  document.body.append(box);
  let words = 0, ends = 0;
  for (const row of node.querySelectorAll(".row")) {
    const left = row.getBoundingClientRect().left, text = row.querySelector(".cut"), end = row.querySelector(".end");
    if (text) words = Math.max(words, text.getBoundingClientRect().right - left);
    if (end) ends = Math.max(ends, end.getBoundingClientRect().width - parseFloat(getComputedStyle(end).paddingLeft));
  }
  const whole = words ? 0 : node.getBoundingClientRect().width + 10;
  box.remove();
  const sides = 5 + 5 + 13, least = words + (ends ? TIGHT + ends : 0) + sides;
  return Math.ceil(Math.max(LEAST, whole, Math.min(MOST, Math.max(least, wide || words + (ends ? AIR + ends : 4) + sides))));
}

/** A whole menu. Of pointer and keys only the one used last marks a row, never both.
 *  wide: its width on the Mac. slim: its signs are all narrow ones. ctx: of the panel, needed when a line has a second menu. */
export async function menuOf(label, rows, { wide = 0, ctx = null, slim = false, ...more } = {}) {
  const ticks = rows.some((r) => r.matches?.('[role="menuitemcheckbox"]'));
  const node = el("div", { class: "rows lines-of" + (ticks ? " ticks" : "") + (slim ? " slim" : ""), role: "menu", "aria-label": label }, ...rows);
  node.addEventListener("pointermove", (e) => {
    if (!e.movementX && !e.movementY) return; // the menu opened under a pointer that rests
    node.classList.remove("by-keys");
    const row = e.target.closest(".row[data-row]");
    if (row && row !== document.activeElement) row.focus({ preventScroll: true, focusVisible: false });
  });
  node.addEventListener("pointerleave", () => { const a = document.activeElement; if (!node.classList.contains("by-keys") && a?.matches(".row") && node.contains(a)) a.blur(); });
  await Promise.all([400, 500, 600].map((w) => document.fonts.load(`${w} 13px Inter`))).catch(() => {}); // the width depends on them
  const width = more.width ?? widthOf(node, wide);
  const keys = (e) => { node.classList.add("by-keys"); return (more.keys?.(e) ?? false) || neighbour(e); };
  const made = { menu: true, ...more, width, node, keys }, heads = rows.filter((r) => SUBS.has(r));
  return heads.length ? beside(made, heads, label, ctx) : made;
}

const GAP = 1, GRACE_MS = 220;
let flown = null; // which second menu is open, for when the view is built anew in the same opening
/** A menu with second ones beside some of its lines. Each is a piece of glass of its own on one sheet that is wide enough
 *  from the start, so that nothing moves when one opens. */
async function beside(main, heads, label, ctx) {
  const css = (n, s) => { Object.assign(n.style, s); return n; }, glass = { padding: "5px", borderRadius: "var(--r-menu)" };
  const before = flown?.label === label && flown.opening === opening ? flown.key : null;
  const left = css(el("div", { class: "cell" }, main.node), { ...glass, width: main.width + "px" });
  const subs = await Promise.all(heads.map(async (line) => {
    const sub = await menuOf(line.dataset.key, SUBS.get(line));
    return { line, sub, can: line.dataset.row !== undefined, box: css(el("div", {}, sub.node), { ...glass, width: sub.width + "px", gridArea: "1 / 1", visibility: "hidden" }) };
  }));
  const right = css(el("div", {}, ...subs.map((s) => s.box)), { display: "grid", alignItems: "start", justifyItems: "start" });
  // The sheet of loose pieces leaves room for their shadows around them; this takes it back.
  const node = css(el("div", {}, left, right), { display: "flex", alignItems: "flex-start", gap: GAP + "px", margin: "1px 25px 25px" });
  const measure = el("div", { class: "menu measure" }, node);
  document.body.append(measure);
  const top = left.getBoundingClientRect().top;
  for (const s of subs) s.box.style.marginTop = Math.round(s.line.getBoundingClientRect().top - top - 5) + "px";
  measure.remove();
  let on = null, timer = 0;
  const calm = () => { clearTimeout(timer); timer = 0; };
  const fly = (s) => {
    calm();
    if (on === s) return;
    on = s;
    flown = { label, opening, key: s?.line.dataset.key ?? null };
    for (const o of subs) {
      o.box.classList.toggle("cell", o === s); o.box.style.visibility = o === s ? "" : "hidden";
      o.line.classList.toggle("open", o === s); o.line.setAttribute("aria-expanded", String(o === s));
    }
    if (node.isConnected) ctx?.draw();
  };
  const first = () => on.sub.node.querySelector("[data-row]")?.focus();
  for (const s of subs) {
    s.line.setAttribute("aria-haspopup", "menu"); s.line.setAttribute("aria-expanded", "false");
    s.line.addEventListener("click", (e) => { if (!s.can) return; fly(s); if (!e.detail) { s.sub.node.classList.add("by-keys"); first(); } });
    s.box.addEventListener("pointermove", calm);
  }
  // On its way to the second menu the pointer crosses other lines of the first: they wait a moment.
  main.node.addEventListener("pointermove", (e) => {
    const row = e.target.closest(".row"), s = subs.find((o) => o.line === row);
    if (!row || (s && s === on)) return calm();
    if (s?.can && !on) fly(s); else if (s?.can || on) { clearTimeout(timer); timer = setTimeout(() => fly(s?.can ? s : null), GRACE_MS); }
  });
  fly(subs.find((s) => s.can && s.line.dataset.key === before) ?? null);
  const keys = (e) => {
    const a = document.activeElement, inside = on && on.sub.node.contains(a), here = inside ? on.sub : main, s = subs.find((o) => o.line === a);
    if (e.key === "ArrowRight" && s?.can) { s.sub.node.classList.add("by-keys"); fly(s); first(); return true; }
    if ((e.key === "ArrowLeft" || e.key === "Escape") && inside && !a.matches(".slider")) { const { line } = on; main.node.classList.add("by-keys"); fly(null); line.focus(); return true; }
    if (here.keys(e)) return true;
    if (a?.matches(".slider")) return false;
    const list = [...here.node.querySelectorAll("[data-row]")], i = list.indexOf(a);
    const to = { ArrowDown: (i + 1) % list.length, ArrowUp: (i <= 0 ? list.length : i) - 1, Home: 0, End: list.length - 1 }[e.key];
    if (to == null) return false;
    if (!inside) fly(null);
    list[to]?.focus();
    return true;
  };
  return { ...main, loose: true, width: main.width + GAP + Math.max(...subs.map((s) => s.sub.width)), node, keys, stop: () => { calm(); main.stop?.(); } };
}

// ---------- what is known from the last opening, so that a menu does not wait for it ----------
const known = {};
/** The answer of before at once and a new one for the next time; the very first may take a quarter of a second. */
function lately(key, name, args, empty) {
  const asked = quiet(name, args).then((v) => { if (v !== KEEP && v != null) known[key] = v; return known[key] ?? empty; });
  return known[key] ?? Promise.race([asked, new Promise((r) => setTimeout(r, 250, empty))]);
}
const recentFiles = async () => (await lately("recent", "folder_list", { path: "mac_into_pc:recents", hidden: false }, {})).items ?? [];
const small = (path) => { const img = el("img", { src: thumbUrl(path, 32), alt: "", draggable: "false" }); img.addEventListener("error", () => img.replaceWith(ic("file"))); return img; };
export async function recentItems() {
  const files = (await recentFiles()).slice(0, 10);
  if (!files.length) return [item("No Recent Items", "", () => {}, "", { off: true })];
  return [head("Documents"), ...files.map((f) => item(f.name, small(f.path), then("That file could not be opened.", "launch", { target: f.path }), "", { key: f.path }))];
}
/** The folders of the recent files. */
export async function recentFolders() {
  const paths = [...new Set((await recentFiles()).map((f) => f.path.replace(/\\[^\\]*$/, "")))].filter((p) => p.length > 3).slice(0, 10);
  if (!paths.length) return [item("No Recent Folders", "", () => {}, "", { off: true })];
  return paths.map((p) => item(p.split("\\").pop(), "folder", then("That folder could not be opened.", "menu_do", { what: "to:" + p }), "", { key: p }));
}
if (live) { recentFiles(); lately("who", "account", {}, {}); lately("key", "force_key", {}, false); }

const WIDE = 283;
export default async function menu(ctx) {
  const [who, key, files] = await Promise.all([lately("who", "account", {}, {}), lately("key", "force_key", {}, false), recentItems()]);
  const open = (label, icon, target) => item(label, icon, then(`${label.replace("\u2026", "")} could not open.`, "launch", { target }));
  const power = (label, value, fallback, hint) => item(label, "", then(fallback, "set_control", { name: "power", value }), hint);
  // These go on in a question of their own: the app closes this menu.
  const asks = (label, what, fallback) => item(label, "", then(fallback, "menu_ask", { what }));
  const name = (who.name ?? "").trim().split(/\s+/).slice(0, 2).join(" ");
  return menuOf("Main menu", [
    item("About This PC", "laptop", then("About This PC could not open.", "small_open", { what: "about", arg: null })), rule(),
    item("System Settings\u2026", "cog", then("System Settings could not open.", "open_window", { name: "settings" })),
    open("App Store", "store", "ms-windows-store:"), rule(),
    item("Recent Items", "", () => {}, "", { sub: files }), rule(),
    item("Force Quit\u2026", "", then("Force Quit could not open.", "small_open", { what: "force", arg: null }), key ? "Ctrl+Alt+Esc" : ""), rule(),
    power("Sleep", "sleep", "Windows did not go to sleep."), asks("Restart\u2026", "restart", "Windows did not restart."), asks("Shut Down\u2026", "shutdown", "Windows did not shut down."), rule(),
    power("Lock Screen", "lock", "Windows did not lock.", "Win+L"), asks(`Log Out${name ? " " + name : ""}\u2026`, "signout", "Windows did not sign out."), rule(),
    item("Mac_into_pc", "", () => {}, "", { sub: [
      open("Windows Settings\u2026", "", "ms-settings:"), item("Start Screen Saver", "", then("The screen saver did not start.", "saver_begin"), "", { off: waits(ctx.settings) }), rule(),
      asks("Quit Mac_into_pc\u2026", "quit", "Mac_into_pc could not quit."),
    ] }),
  ], { wide: WIDE, ctx });
}

// The Apps window: the dark capsule with the field, and under it a sheet of glass with all apps: kinds as capsules, the most used ones on top.
// The field always has the focus; the chosen app is only marked, so typing works at any time.
import { iconUrl, keepDressing, live, sharp } from "./bridge.js";
import "./finder/folders.js";                                 // an icon that only stands in gives way to the real one as soon as that is there
import { paint } from "./icons.js";
import { mockGlass } from "./popup.js";
import { el, ic, invoke, listen, setText, why } from "./panel/parts.js";
import { caret, spot } from "./spot.js";

const COLS = 7;
const html = document.documentElement, $ = (id) => document.getElementById(id);
const [sheet, input, more, caps, list, oops, menu, say] = ["sheet", "q", "more", "caps", "list", "oops", "menu", "say"].map($);
html.dataset.theme ??= "dark"; html.dataset.skin ??= "glass"; // until dress() gets through

let apps = [];               // { name, target, kind, key, words, node, twin }: twin is the one in the row of suggestions
let grid = null;             // grid.json; here only the counts matter
let kind = "", view = "icons", sort = "name";
let worn = "";               // size and style of the pictures as they are
let cells = [], lines = [];  // what is on the sheet: the apps in order, and their numbers line by line
let sel = -1, moved = false; // moved: the arrows are in the grid, no longer in the text
let read = "Reading your apps…", busy = false, opening = 0, heard = false, loads = 0;
let dressed = null;

const dressing = keepDressing();
dressing.then((d) => { dressed = d; freshen(); if (apps.length) draw(); else load(); }); // the address of an icon needs the settings
/** The Mac's glass here, measured in a picture of its Apps window and one of the same desktop without it: light and colour of what lies behind, at the
    top and at the foot of the sheet, and the blur. Nothing gets brighter than `most`; where that is too light for white words, --pale (popup.js) shades them. */
const GLASS = { soft: 14, lightest: .98, fit: { light: [.413, .744], colour: [.638, 1.013], add: 17.4, most: .38 } };
/** 844 as on the Mac, but at most 58 % of the screen's width, as in windows_ui.rs. The height comes from there as `room`. */
const across = () => Math.min(844, Math.floor(.58 * (live ? screen.width : innerWidth)));
const pop = spot(sheet, across, dressing, GLASS), caretMoved = caret(input);
const az = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
/** Without the accents of Latin letters. The vowel signs of Indian scripts are letters of their own and stay. */
const plain = (s) => s.normalize("NFD").replace(/[\u0300-\u036f\u200c\u200d]/g, "").toLowerCase();
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- kinds ----------
// First by words in the name, then by the file or package behind it, for names in other languages. The first kind that fits wins.
const KINDS = [
  ["Utilities", "calculator|clock|settings|terminal|powershell|command prompt|file explorer|notepad|wordpad|snipping tool|recorder|task manager|control panel|store|registry editor|services|event viewer|disk|cleanup|defrag|system|remote desktop|magnifier|narrator|keyboard|7-zip|winrar|everything|powertoys|security|backup|uninstall|run|tools?|character map|quick assist|vpn|password|1password|bitwarden|driver|nvidia|realtek|intel|amd",
    "calculator alarms windowsterminal snippingtool screensketch notepad immersivecontrolpanel administrativetools soundrecorder regedit cmd.exe powershell"],
  ["Productivity & Finance", "word|excel|powerpoint|onenote|outlook|mail|calendar|notion|obsidian|todoist|to do|trello|asana|clickup|evernote|acrobat|reader|pdf|visual studio|code|cursor|github|git|docker|postman|python|idle|node\\.js|android studio|intellij|pycharm|webstorm|notepad\\+\\+|sublime|libreoffice|google docs|docs|sheets|slides|google drive|onedrive|dropbox|project|visio|access|publisher|loop|copilot|chatgpt|claude|gemini|perplexity|chrome|edge|firefox|brave|opera|vivaldi|browser|office|365|journal|sticky notes|whiteboard|power bi|power automate|tally|quickbooks|quicken|money|bank|wallet|paypal|stocks|trading|tradingview",
    "winword excel powerpnt onenote outlook communicationsapps devenv code.exe todos chrome msedge firefox stickynotes"],
  ["Creativity", "paint|photos?|photoshop|illustrator|indesign|lightroom|premiere|after effects|media encoder|adobe|figma|blender|sketchup|layout|style builder|autocad|revit|rhino|lumion|enscape|twinmotion|3ds max|maya|fusion|canva|affinity|gimp|inkscape|krita|davinci|resolve|capcut|clipchamp|obs|obs studio|audacity|camera|video editor|3d viewer|unity|unreal|v-ray|d5 render",
    "mspaint microsoft.paint windows.photos clipchamp windowscamera"],
  ["Information & Reading", "news|weather|maps|google earth|books?|kindle|calibre|dictionary|wikipedia|translator?|feedly|tips|get help|get started|encyclopedia",
    "bingweather bingnews windowsmaps gethelp getstarted kindle"],
  ["Social", "whatsapp|discord|slack|teams|zoom|telegram|signal|messenger|facebook|instagram|linkedin|skype|twitter|snapchat|tiktok|reddit|pinterest|threads|phone link|meet|webex|viber|wechat",
    "whatsapp discord slack msteams zoom.us telegram linkedin skype yourphone"],
  ["Entertainment", "spotify|music|media player|movies|films|tv|vlc|netflix|prime video|disney\\+?|youtube|hulu|plex|kodi|itunes|audible|podcasts?|deezer|tidal|soundcloud|winamp|foobar2000",
    "zunemusic zunevideo spotify vlc netflix itunes wmplayer"],
  ["Games", "games?|xbox|steam|minecraft|roblox|solitaire|chess|gog galaxy|battle\\.net|riot client|valorant|fortnite|ea app|ubisoft connect|geforce now",
    "rungameid gamingapp xbox solitaire minecraft"],
].map(([name, words, files]) => ({ name, words: new RegExp(`(?<![\\p{L}\\p{N}])(?:${words})(?![\\p{L}\\p{N}])`, "u"), files: files.split(" ") }));
const ORDER = [6, 1, 2, 4, 3, 5, 0].map((i) => KINDS[i]);  // a game is a game before it is a tool
const kindOf = (key, target) => (ORDER.find((k) => k.words.test(key)) ?? ORDER.find((k) => k.files.some((f) => target.includes(f))))?.name ?? "Other";

// ---------- the apps ----------
/** How wide the picture of an icon is: a tile of 61, or 22 in the list, is 103 of 128 of it. */
const wide = () => (view === "icons" ? 61 : 22) * 128 / 103;
let made = 0;
function cell(a) {
  const img = el("img", { class: "pic", alt: "", draggable: "false", loading: "lazy", decoding: "async", "data-icon": a.target, src: iconUrl(a.target, sharp(wide())) });
  img.addEventListener("error", () => img.replaceWith(el("span", { class: "pic chip" }, ic("apps"))));
  const node = el("div", { class: "app", role: "option", id: "a" + made++, "aria-selected": "false", title: a.name.length > 14 ? a.name : null }, img, el("span", { class: "name" }, a.name), el("span", { class: "kind" }, a.kind));
  node.app = a;
  return node;
}
function entry({ name, target }) {
  const key = plain(name), a = { name, target, key, words: key.split(/[^\p{L}\p{M}\p{N}]+/u), kind: kindOf(key, target.toLowerCase()), twin: null };
  a.node = cell(a);
  return a;
}
async function load() {
  const mine = ++loads;
  const [a, g] = await Promise.allSettled([invoke("apps"), invoke("grid_get")]);
  if (mine !== loads) return;
  if (g.status === "fulfilled" && g.value) grid = g.value;
  if (a.status === "rejected") { read = "The list of apps could not be read."; if (!apps.length) draw(); return; }
  const old = new Map(apps.map((x) => [x.target + "\n" + x.name, x])), next = new Map();
  for (const x of a.value ?? []) { const k = x.target + "\n" + x.name; if (!next.has(k)) next.set(k, old.get(k) ?? entry(x)); }
  const same = next.size === old.size && [...next.keys()].every((k) => old.has(k));
  apps = [...next.values()].sort((x, y) => az.compare(x.name, y.name));
  read = "No apps were found.";
  // An open sheet is not built again under the pointer when nothing is new.
  if (!same || !apps.length) draw();
}
const used = (a) => grid?.uses?.[a.target] ?? 0;
/** The most used first. Until there are seven, apps from the dock fill the row. */
function suggestions() {
  const most = apps.filter(used).sort((x, y) => used(y) - used(x) || az.compare(x.name, y.name));
  const docked = (dressed?.settings()?.pins ?? []).filter((p) => p.kind === "app").map((p) => apps.find((a) => a.target === p.target) ?? apps.find((a) => a.name === p.name));
  return [...new Set([...most, ...docked.filter(Boolean)])].slice(0, COLS);
}
/** The whole text first: at the start, at a word, anywhere. Then its words in any order. */
function find(text) {
  const parts = text.split(/\s+/), q = parts.join(" "), starts = (a, p) => a.words.some((w) => w.startsWith(p)) || a.key.includes(" " + p);
  const rank = (a) => (a.key.startsWith(q) ? 0 : starts(a, q) ? 1 : a.key.includes(q) ? 2 : parts.every((p) => starts(a, p)) ? 3 : parts.every((p) => a.key.includes(p)) ? 4 : 5);
  return apps.map((a) => [rank(a), a]).filter(([r]) => r < 5).sort((x, y) => x[0] - y[0]).map(([, a]) => a); // apps are in order by name already
}

// ---------- drawing ----------
/** Every app has its elements for as long as the page lives: a new kind, view or question only lays them out again. Scrolling does nothing here. */
function draw() {
  const q = plain(input.value.trim()), here = [...KINDS.map((k) => k.name), "Other"].filter((k) => apps.some((a) => a.kind === k));
  if (!here.includes(kind)) kind = "";
  if (caps.childElementCount !== here.length || here.some((k, i) => caps.children[i].textContent !== k))
    caps.replaceChildren(...here.map((k) => el("button", { type: "button", tabindex: "-1", onclick: () => pick(kind === k ? "" : k) }, k)));
  for (const b of caps.children) b.setAttribute("aria-pressed", String(b.textContent === kind));
  let shown = q ? find(q) : sort === "used" ? [...apps].sort((x, y) => used(y) - used(x)) : apps;
  if (kind) shown = shown.filter((a) => a.kind === kind);
  const icons = view === "icons", first = icons && !q && !kind ? suggestions() : [];
  list.classList.toggle("as-list", !icons);
  freshen();
  cells = [...first.map((a) => (a.twin ??= cell(a))), ...shown.map((a) => a.node)];
  const block = (nodes, name) => el("div", { class: "cells", role: name ? "group" : "presentation", "aria-label": name }, ...nodes), n = first.length;
  list.replaceChildren(...(n ? [block(cells.slice(0, n), "Suggestions"), el("div", { class: "line", role: "presentation" })] : []),
    cells.length ? block(cells.slice(n)) : el("p", { class: "none" }, apps.length ? "No Results" : read));
  lines = [];
  for (const [from, to] of [[0, n], [n, cells.length]]) for (let i = from, w = icons ? COLS : 1; i < to; i += w) lines.push(Array.from({ length: Math.min(w, to - i) }, (_, k) => i + k));
  setText(say, q ? (cells.length ? `${cells.length} app${cells.length > 1 ? "s" : ""}` : "No results") : "");
  moved = false;
  mark(q && cells.length ? 0 : -1);
}
/** One kind only; "" is all of them. */
function pick(k) { kind = k; show(); }
function show() { hush(); list.scrollTop = 0; draw(); caps.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "nearest", inline: "nearest" }); }
function mark(i) {
  for (const e of list.querySelectorAll(".hot")) { e.classList.remove("hot"); e.setAttribute("aria-selected", "false"); }
  sel = i;
  const e = cells[i];
  if (!e) return input.removeAttribute("aria-activedescendant");
  e.classList.add("hot"); e.setAttribute("aria-selected", "true");
  input.setAttribute("aria-activedescendant", e.id);
}
function go(i) {
  moved = i >= 0;
  mark(i);
  if (i < 0) { list.scrollTop = 0; return; }
  const r = cells[i].getBoundingClientRect(), l = list.getBoundingClientRect();
  if (lines[0].includes(i)) list.scrollTop = 0;
  else if (r.top < l.top) list.scrollTop += r.top - l.top;
  else if (r.bottom > l.bottom - 8) list.scrollTop += r.bottom - l.bottom + 8;
}

// ---------- doing ----------
function fail(e, words) { oops.hidden = false; setText(oops, why(e, words)); }
function hush() { oops.hidden = true; setText(oops, ""); }
const close = () => invoke("close_me").catch((e) => { busy = false; fail(e, "The window could not close."); });

/** One more start. The order and the folders are read anew first: the full screen may have changed them. */
async function count(target) {
  const g = await invoke("grid_get");
  grid = await invoke("grid_set", { grid: { ...g, uses: { ...g.uses, [target]: (g.uses?.[target] ?? 0) + 1 } } });
}
async function launch(a) {
  if (!a || busy || !pop.open) return;
  busy = true; hush();
  const mine = opening, start = invoke("launch", { target: a.target });
  start.then(() => count(a.target)).catch(() => {}); // the start itself is handled below; without a count nothing is lost
  // Wait for a quick "no" from Windows, but do not hang around while a slow app starts.
  try { await Promise.race([start, pause(300)]); }
  catch (e) { busy = false; if (mine === opening) fail(e, `${a.name} could not be opened.`); return; }
  if (mine === opening && pop.open) await close(); // busy until the next opening: a second Enter while the sheet fades starts nothing
}
const pinOf = (a) => dressed?.settings()?.pins?.find((p) => p.target === a.target);
async function keep(a) {
  const p = pinOf(a);
  try { p ? await invoke("dock_unpin", { id: p.id }) : await invoke("dock_pin", { target: a.target, name: a.name, kind: "app" }); }
  catch (e) { return fail(e, "The dock could not be changed."); }
  setText(say, p ? `${a.name} is no longer in the dock` : `${a.name} is in the dock`);
}
/** Only some apps are a file that can be shown. The others are shown in the folder of all apps. */
async function reveal(a) {
  const path = a.target.replace(/^shell:AppsFolder\\/i, "");
  try { await (/^[a-z]:\\/i.test(path) ? invoke("reveal", { path }) : invoke("launch", { target: "shell:AppsFolder" })); await close(); }
  catch (e) { fail(e, `${a.name} could not be shown.`); }
}
async function window_(name, page) {
  try { await invoke("open_window", { name, page }); }
  catch (e) { return fail(e, "That window could not open."); }
  close();
}

// ---------- menu ----------
/** items: [text, go, on]; null is a line. on: true or false for things that are chosen, else nothing. x, y: css px in the window; right: x is the right edge. */
function openMenu(label, items, x, y, { right = false, keys = false } = {}) {
  menu.ariaLabel = label;
  menu.replaceChildren(...items.map((i) => {
    if (!i) return el("div", { class: "rule", role: "separator" });
    const [text, go, on] = i, sign = ic("check");
    if (!on) sign.classList.add("blank");
    return el("button", { class: "row", type: "button", tabindex: "-1", role: on == null ? "menuitem" : "menuitemcheckbox", "aria-checked": on == null ? null : String(on), onclick: () => { closeMenu(); go(); } }, ...(items.some((o) => o?.[2] != null) ? [sign] : []), text);
  }));
  menu.hidden = false;
  const s = sheet.getBoundingClientRect(), w = menu.offsetWidth, h = menu.offsetHeight;
  menu.style.left = Math.max(s.left + 8, Math.min(x - (right ? w : 0), s.right - w - 8)) + "px";
  menu.style.top = Math.max(s.top + 8, Math.min(y, s.bottom - h - 8)) + "px";
  (keys ? menu.querySelector("button") : menu).focus();
}
function closeMenu() {
  if (menu.hidden) return;
  menu.hidden = true;
  more.setAttribute("aria-expanded", "false");
  input.focus();
}
function menuKeys(e) {
  const rows = [...menu.querySelectorAll("button")], i = rows.indexOf(document.activeElement);
  const to = { ArrowDown: i + 1, ArrowUp: i < 0 ? -1 : i - 1, Home: 0, End: -1 }[e.key];
  if (e.key === "Escape" || e.key === "Tab") closeMenu();
  else if (to != null) rows.at(to % rows.length).focus();
  else return;
  e.preventDefault();
}
const look = (v, s = sort) => { view = v; sort = s; try { localStorage.setItem("apps", JSON.stringify([view, sort])); } catch { /* it is only forgotten */ } show(); };
more.addEventListener("click", (e) => {
  if (!menu.hidden) return closeMenu();
  const r = more.getBoundingClientRect();
  more.setAttribute("aria-expanded", "true");
  openMenu("View options", [["as Icons", () => look("icons"), view === "icons"], ["as List", () => look("list"), view === "list"], null,
    ["Sort by Name", () => look(view, "name"), sort === "name"], ["Sort by Most Used", () => look(view, "used"), sort === "used"]], r.right, r.bottom + 4, { right: true, keys: !e.detail });
});
function appMenu(a, x, y, keys = false) {
  openMenu(a.name, [["Open", () => launch(a)], null, ["Keep in Dock", () => keep(a), !!pinOf(a)], ["Show in Finder", () => reveal(a)], null, ["Change Icon…", () => window_("settings", "Icons")]], x, y, { keys });
}

// ---------- keys and mouse ----------
input.addEventListener("input", show);
addEventListener("keydown", (e) => {
  if (e.isComposing) return;
  if (!menu.hidden) return menuKeys(e);
  const onButton = e.target.closest?.("button"), bare = !e.ctrlKey && !e.altKey && !e.metaKey, done = () => e.preventDefault();
  if (e.key === "Enter" && e.repeat) return done();
  if (onButton && bare && (e.key === "Enter" || e.key === " ")) return; // the button does its own work
  if (e.key === "Escape") { done(); input.focus(); if (input.value) { input.value = ""; caretMoved(); show(); } else close(); return; }
  if (e.key === "Enter" && bare) { done(); return launch(cells[sel]?.app); }
  if ((e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) && cells[sel]) { done(); const r = cells[sel].getBoundingClientRect(); return appMenu(cells[sel].app, r.left + 40, r.top + 40, true); }
  if (e.key === "Backspace" && kind && !input.value && !e.repeat) { done(); input.focus(); return pick(""); }
  // Tab: the field, the kinds, the view menu. Left and right walk along the kinds.
  const kindAt = [...caps.children].indexOf(document.activeElement);
  if (e.key === "Tab") {
    done();
    const stops = [input, caps.querySelector('[aria-pressed="true"]') ?? caps.firstElementChild, more].filter(Boolean), i = kindAt >= 0 ? 1 : Math.max(0, stops.indexOf(document.activeElement));
    stops[(i + (e.shiftKey ? stops.length - 1 : 1)) % stops.length].focus();
    return;
  }
  if (kindAt >= 0 && bare && /^(ArrowLeft|ArrowRight|Home|End)$/.test(e.key)) {
    done();
    const n = caps.childElementCount, b = caps.children[{ ArrowLeft: (kindAt + n - 1) % n, ArrowRight: (kindAt + 1) % n, Home: 0, End: n - 1 }[e.key]];
    b.focus(); pick(b.textContent);
    return;
  }
  const at = lines.findIndex((l) => l.includes(sel)), col = at < 0 ? 0 : lines[at].indexOf(sel), last = lines.length - 1;
  const line = (n) => { done(); input.focus(); if (lines.length) go(n < 0 ? -1 : lines[Math.min(n, last)][Math.min(col, lines[Math.min(n, last)].length - 1)]); };
  if (!bare) return;
  if (e.key === "ArrowDown") line(moved || sel >= 0 ? Math.min(at + 1, last) : 0);
  else if (e.key === "ArrowUp") { if (sel >= 0) line(at - 1); }
  else if (e.key === "PageDown") line(Math.min(Math.max(at, 0) + 3, last));
  else if (e.key === "PageUp") line(Math.max(at - 3, 0));
  // Left and right belong to the text until the arrows have gone down into the apps.
  else if (moved && !e.shiftKey && /^(ArrowLeft|ArrowRight|Home|End)$/.test(e.key)) { done(); go({ ArrowLeft: Math.max(0, sel - 1), ArrowRight: Math.min(cells.length - 1, sel + 1), Home: 0, End: cells.length - 1 }[e.key]); }
  else if (document.activeElement !== input && (e.key.length === 1 || e.key === "Backspace")) input.focus();
});
sheet.addEventListener("mousedown", (e) => { if (e.target !== input && !e.target.closest("#menu")) e.preventDefault(); });   // the field keeps the focus
let swallow = false;
addEventListener("pointerdown", (e) => { swallow = !menu.hidden && !menu.contains(e.target); if (swallow && !more.contains(e.target)) closeMenu(); else swallow = false; }, true); // this click only puts the menu away
addEventListener("click", (e) => { if (swallow) { swallow = false; e.stopPropagation(); } }, true);
list.addEventListener("click", (e) => { const n = e.target.closest(".app"); if (n) launch(n.app); });
addEventListener("contextmenu", (e) => {
  if (e.target === input) return;
  e.preventDefault();
  const n = e.target.closest?.(".app");
  if (n) { mark(cells.indexOf(n)); appMenu(n.app, e.clientX, e.clientY); }
});
menu.addEventListener("pointermove", (e) => { const b = e.target.closest("button"); if (b && b !== document.activeElement) b.focus(); });
menu.addEventListener("pointerleave", () => { if (!menu.hidden) menu.focus(); });
caps.addEventListener("wheel", (e) => { if (caps.scrollWidth > caps.clientWidth) { e.preventDefault(); caps.scrollLeft += e.deltaY || e.deltaX; } }, { passive: false });

// ---------- opening and closing ----------
function opened(o) {
  closeMenu();
  if (o?.view !== "apps") { pop.hide(); return; }
  opening++; busy = false;
  // An icon that did not come gets another try.
  for (const a of apps) for (const k of ["node", "twin"]) if (a[k]?.querySelector(".chip")) a[k] = k === "node" ? cell(a) : null;
  input.value = ""; kind = ""; caretMoved();
  sheet.style.setProperty("--across", across() + "px");
  show();
  input.focus();
  pop.show(o);
  load();
}

paint();
try { const [v, s] = JSON.parse(localStorage.getItem("apps")) ?? []; if (v === "list") view = v; if (s === "used") sort = s; } catch { /* nothing kept */ }
/** Another icon style or pack, view or screen: the same cells, new pictures. They are whole pixels wide, and exactly these are asked for, so nothing is made soft. */
function freshen() {
  const css = wide(), size = sharp(css), now = `${size} ${iconUrl("", size)}`;
  if (now === worn) return;
  worn = now;
  html.style.setProperty("--wide", Math.round(css * devicePixelRatio) / devicePixelRatio + "px");
  for (const a of apps) for (const n of [a.node, a.twin]) { const i = n?.querySelector("img"); if (i) i.src = iconUrl(a.target, size); }
}
listen("settings-changed", freshen);
listen("look-changed", freshen); // tinted icons follow the colour of the wallpaper
const hearing = listen("apps-open", (o) => { if (o?.view) heard = true; opened(o); });
if (live) {
  // Opened before this page could hear it: ask once, and once more with the first focus.
  const missed = async () => {
    if (heard || pop.open) return;
    const o = await invoke("apps_current").catch(() => null);
    if (o?.view && !heard && !pop.open) opened(o);
  };
  hearing.then(missed); addEventListener("focus", () => setTimeout(missed, 250), { once: true });
} else mockGlass(sheet).then((glass) => opened({ view: "apps", glass, room: 616 - 102 * Math.min(3, Math.ceil(Math.max(0, 616 - .62 * innerHeight) / 102)) }));

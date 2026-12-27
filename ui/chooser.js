// The panel for Open, Save and choosing a folder. Another program asks, its own window from Windows is hidden, and this one takes its place; what is
// chosen here goes back to that window (app/src/dialogs.rs). Views, side and menus are those of the Finder. Nothing here changes a file but New Folder.
import { live, call, on, keepDressing, iconUrl, thumbUrl, sharp as px } from "./bridge.js";
import "./window.js";
import { paint } from "./icons.js";
import { createViews } from "./finder/views.js";
import { createSide, signOf, tagOf } from "./finder/side.js";
import { openMenu as menu, closeMenu, menuOpen, el, page } from "./finder/menu.js";
import { diskOf, stemLength } from "./finder/select.js";
import { findPack, folderIcon, isDrive, learn, lineSign } from "./finder/folders.js";

const sample = live ? null : await import("./chooser-sample.js");
const $ = (id) => document.getElementById(id), root = document.documentElement, sheet = $("sheet"), content = $("content");
paint(); for (const b of document.querySelectorAll("[data-line]")) b.append(lineSign(b.dataset.line));

// ---------- what is remembered: sizes, the way of looking, places ----------
const VIEWS = ["icons", "list", "columns"], WIDE = 800, HIGH = 500, NAMES = 96, LEAST = [620, 380], CLOSED = 440;
const keep = { w: WIDE, h: HIGH, view: "", unfolded: false, width: 160, by: "name", down: false, recent: [], last: {} };
try { const had = JSON.parse(localStorage.getItem("chooser") ?? "{}"); for (const k in keep) if (typeof had[k] === typeof keep[k]) keep[k] = had[k]; } catch { /* the first time */ }
const save = (patch) => { Object.assign(keep, patch); try { localStorage.setItem("chooser", JSON.stringify(keep)); } catch { /* then only for now */ } };

// ---------- paths ----------
const flat = (p) => (p ?? "").replace(/\\+$/, "").toLowerCase(), same = (a, b) => flat(a) === flat(b), own = (p) => p.startsWith("mac_into_pc:");
const lastOf = (p) => p.replace(/\\+$/, "").split("\\").pop() || p, parentOf = (p) => { const up = p.replace(/\\+$/, "").replace(/\\[^\\]*$/, ""); return /^[a-z]:$/i.test(up) ? up + "\\" : up; };
const join = (dir, name) => dir.replace(/\\+$/, "") + "\\" + name;
const OURS = { "mac_into_pc:recents": "Recents", "mac_into_pc:computer": "This PC", "mac_into_pc:shared": "Shared" }, nameOf = (p) => OURS[p] ?? tagOf(p) ?? (isDrive(p) ? places?.drives.find((d) => same(d.path, p))?.name : null) ?? lastOf(p);
const why = (e, or = "That did not work. Try again.") => typeof e === "string" && e ? e : or;

let ask = null, settings = {}, places = null, hidden = false;
const saves = () => ask.kind === "save", folders = () => ask.kind === "folder";

// ---------- which files the program takes ----------
/** "Pictures (*.png;*.jpg)": the endings stand at the end. Without them nobody knows, and then everything may be chosen. */
const signsOf = (type) => { const m = /\(([^()]*\*[^()]*)\)\s*$/.exec(type ?? ""); return m ? m[1].split(/[;,\s]+/).filter(Boolean) : []; };
const globs = new Map();
const glob = (g) => { if (!globs.has(g)) globs.set(g, g === "*.*" || g === "*" ? /^/ : new RegExp("^" + g.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".") + "$", "i")); return globs.get(g); };
const fits = (e) => { const l = signsOf(ask.types[ask.at]), name = lastOf(e.path); return !l.length || /\.lnk$/i.test(name) || l.some((g) => glob(g).test(name)); };
const may = (e) => e.is_dir || (ask.kind === "open" && !/^shell:/i.test(e.path) && fits(e));

// ---------- the views ----------
const t = { path: null, folder: null, deep: null, asks: new Map(), history: [], at: -1, turn: 0, waiting: false, failed: null, query: "", found: null, find: 0, hand: 0 };
const icon = (e, size) => e.is_dir ? folderIcon(e, size) : live ? iconUrl(e.path, px(size)) : sample.sampleIcon(e);
const thumb = (e, size) => live ? `${thumbUrl(e.path, px(size))}&v=${e.modified}` : sample.samplePicture(e) ?? sample.sampleIcon(e);
let tagged = new Map(), tagNames = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"];
const host = el("div", "tabhost"); content.append(host);
const views = createViews(host, {
  may, one: () => !ask.several, refused: (e) => { if (e && saves()) named(lastOf(e.path)); },   // the real name, with an ending that Windows may hide
  open: (e) => { if (e.is_dir) go(e.path); else if (may(e) && ask.kind === "open") answer([e.path]); }, changed: () => facts(), menu: (list, x, y) => fileMenu(list[0], { x, y }),
  sort: (by, down = by === keep.by ? !keep.down : ["modified", "created", "size"].includes(by)) => { save({ by, down }); put(true); }, quicklook: (e) => call("quicklook", { path: e.path }).catch(fail),
  list: (path) => read(path), icon, thumb, tags: (path) => tagged.get(flat(path)) ?? [], info: (path) => call("file_info", { path }), canTag: () => false,
});
host.addEventListener("finder-at", (e) => { if (t.waiting) return; const p = e.detail?.path; t.deep = p && t.folder && !same(p, t.folder.path) ? p : null; draw(); watch(); });
host.addEventListener("scroll", (e) => document.querySelector("main").classList.toggle("moved", e.target.scrollTop > 0), { capture: true, passive: true });
const sel = () => t.failed || t.waiting ? [] : views.selected();
/** Folders that the views read themselves: columns, and those opened in the list. */
function read(path) {
  const k = flat(path), job = { path, folder: t.asks.get(k)?.folder ?? null }; t.asks.delete(k); t.asks.set(k, job);
  return call("folder_list", { path, hidden }).then((f) => { if (t.asks.get(k) === job) { job.folder = f; if (same(t.deep, path)) draw(); } return f; });
}
/** The folder that a new one or a saved file goes into: in columns the deepest open one. */
const here = () => t.deep && !t.query ? t.asks.get(flat(t.deep))?.folder ?? { path: t.deep, name: nameOf(t.deep), crumbs: [...t.folder?.crumbs ?? [], { name: nameOf(t.deep), path: t.deep }], writable: true, items: null } : t.folder;
/** Its path on a disk, or null for a list of ours. */
const disk = () => { const f = t.waiting ? null : here(); return f ? diskOf(f) : t.path && !own(t.path) ? t.path : null; };

/** The last place asked for wins. */
async function go(path, { select = null, push = true, focus = true } = {}) {
  if (!path) return;
  if (push && !same(t.history[t.at], path)) { t.history.splice(t.at + 1); t.history.push(path); t.at = t.history.length - 1; }
  closeMenu(false); const my = ++t.turn, held = content.contains(document.activeElement); endFind(); t.path = path; t.waiting = true; t.deep = null; t.asks.clear(); draw();
  const slow = setTimeout(() => { if (my === t.turn) { $("wait").hidden = false; host.classList.add("slow"); } }, 250);
  let folder = null, failed = null;
  try { folder = await call("folder_list", { path, hidden }); } catch (e) { failed = why(e, "This folder cannot be shown."); }
  clearTimeout(slow); if (my !== t.turn) return;
  t.waiting = false; t.folder = folder; t.failed = failed; if (folder) t.path = folder.path; $("wait").hidden = true; host.classList.remove("slow"); host.classList.toggle("failed", !!failed); host.inert = !!failed;
  if (folder) { put(false, select); if (focus && (held || !typing())) views.focus(); }
  draw(); watch(); return !failed;
}
function put(stay = false, select = null) {
  if (!t.folder) return; let f = t.folder;
  if (t.query) { const q = t.query.toLowerCase(), first = f.items.filter((e) => e.name.toLowerCase().includes(q)), seen = new Set(first.map((e) => flat(e.path))); f = { ...f, items: [...first, ...(t.found ?? []).filter((e) => !seen.has(flat(e.path)))].map((e) => ({ ...e, second: own(e.path) ? "" : parentOf(e.path).split("\\").join(" \u203a ") })) }; }
  if (folders()) f = { ...f, items: f.items.filter((e) => e.is_dir || !/^shell:/i.test(e.path)) };
  views.show(f, { view: t.query ? "list" : keep.view, sort: { by: keep.by, down: keep.down }, group: false, size: 64, preview: false, about: false, keep: stay, found: !!t.query, h24: !!settings.clock24, select: select ? [select] : stay ? sel().map((e) => e.path) : [] });
}
async function reload() {
  if (t.waiting || t.failed || !t.folder) return; const my = t.turn;
  try { const f = await call("folder_list", { path: t.folder.path, hidden }); if (my === t.turn) { t.folder = f; put(true); facts(); } } catch { if (my === t.turn) go(t.path, { push: false, focus: false }); }
}
const back = (d) => { const to = t.at + d; if (to < 0 || to >= t.history.length) return; const from = t.path; t.at = to; go(t.history[to], { push: false, select: same(parentOf(from), t.history[to]) ? from : null }); };
const up = () => { const p = t.deep ? parentOf(t.deep) : t.folder?.parent ?? (isDrive(t.path) ? "mac_into_pc:computer" : null); if (p) go(p, { select: t.deep ?? t.path }); };
let watched = "", soon = 0;
function watch() { clearTimeout(soon); soon = setTimeout(() => { const path = t.folder?.path ?? null, also = [...t.asks.values()].slice(-16).map((j) => j.path), k = JSON.stringify([path, also]); if (k === watched) return; watched = k; call("folder_watch", { path, also }).catch(() => { watched = ""; }); }, 120); }

// ---------- what stands around ----------
const side = createSide($("side"), { go: (p) => go(p), eject: () => {}, menu: () => {}, width: (width) => save({ width }), has: (p) => !["mac_into_pc:trash", "mac_into_pc:apps"].includes(p) && (ask.kind === "open" || !(p === "mac_into_pc:recents" || tagOf(p))) });
const showPlaces = () => { if (places) { side.show({ ...places, drives: places.drives.map((d) => ({ ...d, eject: false })), cloud: places.cloud.map((d) => ({ ...d, eject: false })) }, tagNames); side.here(t.path); } };
const picture = (path, name) => { const s = signOf(path); if (s) return s; const im = el("img"); im.alt = ""; im.draggable = false; im.src = folderIcon({ path, name }, 16); return im; };
let drawnAs = "";
function draw() {
  const f = here(), path = t.waiting || !f ? t.path : f.path, name = f && !t.waiting ? f.name : nameOf(t.path ?? ""), to = t.waiting ? path : disk() ?? path, k = JSON.stringify([path, name, to]);
  if (k !== drawnAs) {
    drawnAs = k; const [sign, word] = $("here").children; sign.replaceChildren(picture(path, name)); word.textContent = $("here").title = name; $("here").setAttribute("aria-label", `Folder: ${name}`);
    const w = $("where"); w.replaceChildren(el("span", "sign"), el("span", "cut", own(to) ? name : nameOf(to))); w.firstChild.append(picture(to, nameOf(to))); w.title = to;
  }
  $("back").disabled = t.at < 1; $("forward").disabled = t.at >= t.history.length - 1; side.here(t.path);
  $("nothing").hidden = !t.failed; if (t.failed) { $("nothing").children[0].textContent = t.failed; $("nothing").children[1].textContent = "Try again, or choose another place."; }
  for (const b of $("views").querySelectorAll("button")) { const is = b.dataset.view === (t.query ? "list" : keep.view); b.setAttribute("aria-checked", is); b.tabIndex = is ? 0 : -1; }
  facts();
}
/** Whether the default button has something to do. */
function facts() {
  if (!ask) return; const list = sel(), f = here(), can = f && !t.waiting && f.writable && diskOf(f);
  $("ok").disabled = ask.waits || (saves() ? !$("name").value.trim() || !(disk() || full($("name").value)) : folders() ? !(list[0] ?? disk()) : !list.length);
  $("new").disabled = !can;
}
let sayEnd = 0;
function say(text) { const p = root.classList.contains("closed") || !$("trouble").hidden ? $("trouble") : $("say"); clearTimeout(sayEnd); p.textContent = text; p.hidden = false; if (p === $("trouble")) fit(); sayEnd = setTimeout(quiet, 7000); }
function quiet() { clearTimeout(sayEnd); $("say").hidden = true; if (!$("trouble").hidden) { $("trouble").hidden = true; fit(); } }
function fail(e) { if (e !== "") say(why(e)); }

// ---------- menus ----------
if (live) page.low = () => Math.min(innerHeight, screen.availTop + screen.availHeight - screenY);
/** Folded up, the window is lower than a menu: it gets room below the sheet while one is open. Nothing is drawn there. */
async function openMenu(rows, at, label) {
  if (!root.classList.contains("closed") || menuOpen()) return menu(rows, at, label);
  await fit(360); if (live) await new Promise((r) => setTimeout(r, 30));   // the page has the new height a moment later
  if (root.classList.contains("closed")) menu(rows, at, label, () => setTimeout(() => { if (!menuOpen()) fit(); }, 130));
}
const visit = (path) => () => go(path, { focus: !typing() });
const placeRow = (p, name = nameOf(p)) => ({ label: name, name, sign: signOf(p) ? undefined : "folder", on: same(p, disk() ?? t.path), run: visit(p) });
const recent = (skip) => keep.recent.filter((p) => !skip.some((s) => same(s, p))).slice(0, 6);
function hereMenu(at) {
  const up_ = [...here()?.crumbs ?? []].reverse(), old = recent(up_.map((c) => c.path)); if (!up_.length) return;
  openMenu([...up_.map((c) => placeRow(c.path, c.name)), null, ...(old.length ? [{ label: "Recent Places", off: true, on: false, sign: undefined }, ...old.map((p) => placeRow(p))] : [])], at, "Folder");
}
function whereMenu() {
  const now = disk() ?? t.path, fav = (places?.favourites ?? []).filter((p) => !own(p.path)), old = recent([now, ...fav.map((p) => p.path)]), known = fav.some((p) => same(p.path, now));
  openMenu([...(known ? [] : [placeRow(now), null]), { label: "Favorites", off: true, on: false }, ...fav.map((p) => placeRow(p.path, p.name)), ...(places?.cloud ?? []).map((p) => placeRow(p.path, p.name)), null, ...(old.length ? [{ label: "Recent Places", off: true, on: false }, ...old.map((p) => placeRow(p)), null] : []), { label: "Other\u2026", on: false, run: () => unfold(true) }], $("where"), "Where");
}
/** The endings are for us: the name says enough, unless two are alike. */
const typeWords = () => { const short = ask.types.map((s) => signsOf(s).length ? s.replace(/\s*\([^()]*\)\s*$/, "") || s : s); return short.map((s, i) => short.indexOf(s) === short.lastIndexOf(s) ? s : ask.types[i]); };
const typeMenu = () => openMenu(typeWords().map((label, i) => ({ label, on: i === ask.at, run: () => pickType(i) })), $("type"), "Format");
async function pickType(at) {
  if (at === ask.at) return;
  ask.at = at; showType(); put(true); draw(); if (!saves()) return;
  // The window of Windows knows what this does to the ending of a name.
  try {
    const name = await call("chooser_type", { at, name: untouched() ? null : $("name").value }); if (typeof name !== "string" || ask.at !== at) return;
    theirs(name); if (ending()) { win.name = null; fill(whole(name)); }   // the person chose this ending, and now it is there: the name is written as it stands here
    if (document.activeElement === $("name")) stem();
  } catch (e) { fail(e); }
}
function showType() { const s = $("type").firstElementChild; s.textContent = typeWords()[ask.at] ?? ""; $("type").title = ask.types[ask.at] ?? ""; }
function fileMenu(e, at) {
  const by = [["name", "Name"], ["kind", "Kind"], ["modified", "Date Modified"], ["size", "Size"]].map(([k, label]) => ({ label, on: keep.by === k, run: () => { save({ by: k, down: k === keep.by ? !keep.down : k === "modified" || k === "size" }); put(true); } }));
  openMenu([...(e && !e.is_dir ? [{ label: "Quick Look", key: "Space", run: () => call("quicklook", { path: e.path }).catch(fail) }, null] : e ? [{ label: "Open", run: () => go(e.path) }, null] : []),
    ...(ask.kind === "open" ? [] : [{ label: "New Folder", key: "Ctrl+Shift+N", off: $("new").disabled, run: newFolder }, null]), { label: "Sort By", sub: by }, { label: `${hidden ? "Hide" : "Show"} Hidden Files`, run: toggleHidden }], at, e?.name ?? "Folder");
}
function toggleHidden() { hidden = !hidden; t.asks.clear(); reload(); }

// ---------- search ----------
function endFind() { clearTimeout(t.soon); t.find++; if (t.query && t.folder) call("folder_find", { path: t.folder.path, q: "" }).catch(() => {}); t.query = ""; t.found = null; $("q").value = ""; $("clear").hidden = true; }
function find(text) {
  const q = text.trim(); $("clear").hidden = !text; if (q === t.query) return;
  if (!q) { endFind(); put(); return draw(); }
  if (!t.folder || t.waiting) return;
  clearTimeout(t.soon); const my = ++t.find, turn = t.turn; t.query = q; t.found = (t.found ?? []).filter((e) => e.name.toLowerCase().includes(q.toLowerCase())); put(); draw();
  t.soon = setTimeout(async () => { try { const found = await call("folder_find", { path: t.folder.path, q }); if (my !== t.find || turn !== t.turn) return; t.found = found; put(true); facts(); } catch (e) { if (my === t.find) fail(e); } }, 300);
}

// ---------- the name ----------
const full = (s) => /^([a-z]:\\|\\\\[^\\]+\\[^\\]+)/i.test(s.trim());
/** What the window of Windows shows as the name, null once we have written there. Where Windows hides endings only that window knows the whole name:
 *  as long as the person leaves it as it is, it is never written, see chooser_keep. And it stands here as it stands there: whether "report" has a
 *  hidden ending, or none and gets none, nobody can say. */
const win = { name: null };
let real = null;   // the whole name of a file that was clicked
const untouched = () => { const v = $("name").value; return win.name !== null && v === win.name && v !== real; };
/** The ending that the chosen type stands for, when there is just one and Windows does not show it. */
const ending = () => { const l = signsOf(ask.types[ask.at]), m = l.length === 1 && /^\*(\.[^*?]+)$/.exec(l[0]); return ask.hides && m ? m[1] : ""; };
const ends = (name) => { const e = ending(); return !!e && name.length > e.length && name.toLowerCase().endsWith(e.toLowerCase()); };
const whole = (name) => !name || /[*?]/.test(name) || ends(name) ? name : name + ending();
function fill(name) { $("name").value = name; facts(); }
/** The name of Windows' window. */
function theirs(name) { real = null; fill(win.name = name); }
/** The name of a file: this one and no other. */
function named(name) { real = name; fill(name); }
/** The part before the ending is chosen. Where endings are hidden a dot is one only when we know so. */
const stem = () => { const n = $("name"), v = n.value; n.focus(); n.setSelectionRange(0, ends(v) ? v.length - ending().length : ask.hides && real !== v ? v.length : stemLength({ name: v, path: v, is_dir: false })); };
/** The name in the window of Windows has changed since: somebody typed before the panel was there, or the program had second thoughts. It stays
 *  there as it is, for its ending may be hidden. What was typed here meanwhile comes behind it. */
function early(typed) {
  const n = $("name"), mine = untouched() ? null : n.value, at = typed.length + (mine === null ? 0 : n.selectionStart);
  if (mine === null) theirs(typed); else { win.name = real = null; fill(typed + mine); }
  if (document.activeElement === n) n.setSelectionRange(at, at);
}

// ---------- the answer ----------
const remember = (path, folder = path) => { save({ recent: [folder, ...keep.recent.filter((p) => !same(p, folder))].slice(0, 8), last: { ...Object.fromEntries(Object.entries(keep.last).slice(-40)), [ask.program]: folder } }); };
async function answer(paths, exact = false) {
  if (ask.waits) return; quiet(); if (saves()) win.name = null; if (paths[0]) { const f = folders() ? paths[0] : parentOf(paths[0]); remember(f); }
  waits(true); try { await call("chooser_answer", { paths, at: ask.types.length ? ask.at : null, exact }); } catch (e) { waits(false); fail(e); }
}
/** The name as Windows' window has it, into the folder that is shown here. */
async function keepName() { if (ask.waits) return; quiet(); const folder = disk(); remember(folder); waits(true); try { await call("chooser_keep", { folder, name: win.name }); } catch (e) { waits(false); fail(e); } }
function press() {
  if ($("ok").disabled) return; const list = sel();
  if (saves()) {
    if (untouched() && disk()) return keepName();
    const name = $("name").value.trim(); if (full(name)) return answer([name]);
    if (/[\\/:*?"<>|]/.test(name)) { say("A name cannot hold any of these signs: \\ / : * ? \" < > |"); return stem(); }
    const exact = name === real || ends(name), dir = !exact && here()?.items?.find((e) => e.is_dir && e.name.toLowerCase() === name.toLowerCase()); if (dir) return go(dir.path);   // as in Windows: the name of a folder leads into it
    return answer([join(disk(), name)], exact);   // not exact: Windows may add an ending, as when it is typed in its own window
  }
  if (folders()) return answer([list[0]?.path ?? disk()]);
  const files = list.filter((e) => !e.is_dir); return files.length ? answer(files.map((e) => e.path)) : go(list[0].path);
}
const cancel = () => { waits(true); call("chooser_cancel").catch((e) => { waits(false); fail(e); }); };
/** Windows' own window again, with what was chosen so far. */
function original() {
  const file = ask.kind === "open" ? sel().find((e) => !e.is_dir) : null; waits(true);
  call("chooser_windows", { folder: file ? parentOf(file.path) : disk(), name: saves() ? untouched() ? null : $("name").value : file ? lastOf(file.path) : null, at: ask.types.length ? ask.at : null }).catch((e) => { waits(false); fail(e); });
}
/** Something else has the word: a question of Windows, or the program that thinks. */
let focusWas = null;
function waits(on) {
  if (!!ask.waits === on) return; ask.waits = on; if (on) { closeMenu(false); focusWas = document.activeElement; }
  root.classList.toggle("waits", on); sheet.inert = on; facts(); if (!on) (focusWas?.isConnected && focusWas !== document.body ? focusWas : saves() ? $("name") : { focus: views.focus }).focus();
}
async function newFolder() {
  const to = disk(); if (ask.kind === "open" || $("new").disabled || !to) return;
  if (root.classList.contains("closed")) await unfold(true);
  try { const [made] = await call("file_do", { what: "new-folder", paths: [], to, name: null }) ?? []; if (made) await go(made); } catch (e) { fail(e); }
}

// ---------- Go to the folder ----------
let cameFrom = null;
function goTo(text = "") { if (!$("goto").hidden) return; closeMenu(false); cameFrom = document.activeElement; $("goto").hidden = false; $("goto").querySelector("p").textContent = ""; const i = $("path"); i.value = text || disk() || ""; if (root.classList.contains("closed")) fit(); i.focus(); text ? i.setSelectionRange(text.length, text.length) : i.select(); }
function shutGoTo() { $("goto").hidden = true; if (root.classList.contains("closed")) fit(); (cameFrom?.isConnected ? cameFrom : content).focus?.(); }
/** A folder is entered, a file is chosen in its folder, and its name taken in Save. */
async function take(path) {
  const info = await call("file_info", { path }), from = t.path;
  if (info.is_dir) { if (await go(path)) return; const e = t.failed; if (e) { await go(from, { push: false }); throw e; } return; }
  if (saves()) named(lastOf(path)); return go(parentOf(path), { select: path });
}
$("goto").querySelector("form").addEventListener("submit", async (e) => {
  e.preventDefault(); let p = $("path").value.trim().replace(/^"(.*)"$/, "$1").replaceAll("/", "\\"); const home = places?.favourites.find((x) => x.sign === "home")?.path ?? parentOf(places?.favourites.find((x) => x.sign === "documents")?.path ?? "");
  if (/^~(\\|$)/.test(p) && home) p = home + p.slice(1); else if (/^[a-z]:$/i.test(p)) p += "\\"; else if (!full(p) && disk()) p = join(disk(), p);
  try { await take(p); shutGoTo(); } catch (x) { $("goto").querySelector("p").textContent = why(x, "There is no such folder."); $("path").focus(); }
});
$("goto-no").addEventListener("click", shutGoTo);

// ---------- size ----------
let asked = "";
/** Tells how large the sheet wants to be; the window follows. `below`: more room under it. */
function fit(below = 0) {
  const closed = root.classList.contains("closed"); let w = closed ? CLOSED : keep.w, h = keep.h + (saves() ? NAMES : 0);
  if (closed) { sheet.style.width = CLOSED + "px"; h = sheet.offsetHeight; sheet.style.width = ""; }
  const k = [w, h, below].join(); if (k === asked) return Promise.resolve(); asked = k; return call("chooser_shape", { w, h, below }).catch(() => {});
}
async function unfold(on) { if (root.classList.contains("closed") === !on) return; save({ unfolded: on }); fold(!on); await fit(); if (on) reload(); }
function fold(closed) { root.classList.toggle("closed", closed); const b = $("fold"); b.setAttribute("aria-expanded", !closed); b.setAttribute("aria-label", b.title = closed ? "Show the folders" : "Hide the folders"); $("new").hidden = closed || ask.kind === "open"; }
for (const [dx, dy, css, cursor] of [[-1, 0, "left:0;top:26px;bottom:26px;width:6px", "ew"], [1, 0, "right:0;top:26px;bottom:26px;width:6px", "ew"], [0, 1, "left:26px;right:26px;bottom:0;height:6px", "ns"], [-1, 1, "left:0;bottom:0;width:18px;height:18px", "nesw"], [1, 1, "right:0;bottom:0;width:18px;height:18px", "nwse"]]) {
  const g = el("div", "grip"); g.style.cssText = `${css};cursor:${cursor}-resize`; g.setAttribute("aria-hidden", "true"); sheet.append(g);
  g.addEventListener("pointerdown", (e) => {
    if (e.button) return; e.preventDefault(); g.setPointerCapture(e.pointerId); const at = [e.screenX, e.screenY, sheet.offsetWidth, sheet.offsetHeight - (saves() ? NAMES : 0)]; let frame = 0, last = e;
    // It stays in the middle over the program, so it grows to both sides.
    const move = (m) => { last = m; frame ||= requestAnimationFrame(() => { frame = 0; keep.w = Math.round(Math.max(LEAST[0], at[2] + 2 * dx * (last.screenX - at[0]))); keep.h = Math.round(Math.max(LEAST[1], at[3] + dy * (last.screenY - at[1]))); fit(); }); };
    g.addEventListener("pointermove", move); g.addEventListener("lostpointercapture", () => { g.removeEventListener("pointermove", move); save({}); }, { once: true });
  });
}

// ---------- mouse and keys ----------
const typing = (e = document.activeElement) => !!e?.matches?.("input, textarea");
const setView = (v) => { save({ view: v }); t.deep = null; t.asks.clear(); if (!t.query) put(true); draw(); if (content.contains(document.activeElement)) views.focus(); };
$("views").addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) setView(b.dataset.view); });
$("views").addEventListener("keydown", (e) => { const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (!d) return; e.preventDefault(); e.stopPropagation(); const all = [...$("views").querySelectorAll("button")], to = all[(all.indexOf(e.target.closest("button")) + d + 3) % 3]; setView(to.dataset.view); to.focus(); });
for (const [id, f] of Object.entries({ back: () => back(-1), forward: () => back(1), here: () => hereMenu($("here")), where: whereMenu, type: typeMenu, fold: () => unfold(root.classList.contains("closed")), new: newFolder, ok: press, cancel, windows: original, extra: original, look: () => $("q").focus(), clear: () => { endFind(); put(); draw(); views.focus(); } })) $(id).addEventListener("click", f);
$("nothing").querySelector("button").addEventListener("click", () => go(t.path, { push: false }));
$("q").addEventListener("input", () => find($("q").value)); $("name").addEventListener("input", () => { quiet(); facts(); });
// Buttons leave the keyboard where it is, as on the Mac.
document.addEventListener("mousedown", (e) => { const b = e.target.closest?.("button"); if (b && !content.contains(b) && !b.closest(".pop-menu, #nothing, #goto")) e.preventDefault(); });
document.addEventListener("contextmenu", (e) => { if (!typing(e.target)) e.preventDefault(); });
addEventListener("mouseup", (e) => { if (e.button === 3 || e.button === 4) { e.preventDefault(); if (!ask.waits && !root.classList.contains("closed")) back(e.button === 3 ? -1 : 1); } });
addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false, capture: true });
const KEYS = { "a+ArrowLeft": () => back(-1), "a+ArrowRight": () => back(1), "a+ArrowUp": up, "c+ArrowUp": up, "c+BracketLeft": () => back(-1), "c+BracketRight": () => back(1), "c+s+KeyN": () => newFolder(), "c+s+KeyG": () => goTo(), "c+KeyF": () => { if (!root.classList.contains("closed")) { $("q").focus(); $("q").select(); } }, "c+Digit1": () => setView("icons"), "c+Digit2": () => setView("list"), "c+Digit3": () => setView("columns"), "c+s+Period": toggleHidden, "F5": () => reload(), "c+KeyR": () => reload(), "c+KeyD": () => { const d = places?.favourites.find((p) => p.sign === "desktop"); if (d) go(d.path); } };
document.addEventListener("keydown", (e) => {
  if (e.defaultPrevented || e.isComposing || menuOpen() || !ask) return;
  const a = e.target, field = typing(a), word = (e.ctrlKey ? "c+" : "") + (e.altKey ? "a+" : "") + (e.shiftKey ? "s+" : "") + (e.code || e.key), graph = e.getModifierState?.("AltGraph");
  if (!$("goto").hidden) { if (e.key === "Escape") { e.preventDefault(); shutGoTo(); } return; }
  if (e.key === "Escape") { e.preventDefault(); if (t.query) { endFind(); put(); draw(); return views.focus(); } return e.repeat ? undefined : cancel(); }
  if (KEYS[word] && !graph && !(field && /^a\+Arrow(Left|Right)|^c\+Arrow/.test(word))) { e.preventDefault(); if (!e.repeat) KEYS[word](); return; }
  if (a === $("q") && (e.key === "Enter" || e.key === "ArrowDown")) { e.preventDefault(); views.focus(); if (!sel().length) views.key(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown" })); return; }
  if (e.key === "/" && !graph && (a === $("name") || !field)) { e.preventDefault(); return goTo(); }
  if (e.key === "Enter" && !e.ctrlKey && !e.altKey) { if (a.closest?.("button")) return; e.preventDefault(); if (!e.repeat) press(); return; }
  if (field) { if (e.ctrlKey && /^Key[POSGHJU]$/.test(e.code)) e.preventDefault(); return; }
  if (e.key === "Backspace") { e.preventDefault(); return back(-1); }
  if ((e.ctrlKey && (e.code === "KeyO" || e.key === "ArrowDown"))) { e.preventDefault(); return press(); }
  if (e.key === " " && a.closest?.("button")) return;
  if (content.contains(a) && !t.waiting && !t.failed && views.key(e)) return e.preventDefault();
  if ((e.ctrlKey && /^[a-z]$/i.test(e.key)) || e.key === "F3" || e.key === "F7") e.preventDefault();   // print, find and save of the browser
});
const greyed = () => { const a = document.activeElement; if (!a?.closest?.(".pop-menu")) content.classList.toggle("away", !document.hasFocus() || t.waiting || !(a === document.body || content.contains(a))); };
for (const ev of ["focusin", "focusout"]) document.addEventListener(ev, () => queueMicrotask(greyed));
for (const ev of ["blur", "focus"]) addEventListener(ev, greyed);

// ---------- from outside ----------
on("finder-drop", (d) => { sheet.classList.toggle("drop", d?.kind === "over"); if (d?.kind === "drop" && d.paths?.[0] && !ask?.waits) take(d.paths[0]).catch(fail); });
on("folder-changed", (d) => { if (d?.path && (same(d.path, t.folder?.path) || t.asks.has(flat(d.path)))) reload(); });
const setTags = (all) => { if (!all) return; if (all.colors?.length) tagNames = all.colors; tagged = new Map(Object.entries(all.of ?? {}).map(([p, names]) => [flat(p), names])); if (ask) { showPlaces(); views.tagged(); } };
on("tags-changed", setTags);
on("settings-changed", (s) => { settings = { ...s }; });
/** What changed about the window of the program: { several, more, waits, folder, typed, say }. */
const hears = on("chooser", (now) => {
  if (!ask || !now) return; const { waits: w, folder, typed, say: words, ...rest } = now; Object.assign(ask, rest); if ("more" in rest) { $("extra").hidden = !ask.more; if (root.classList.contains("closed")) fit(); }
  if (typeof w === "boolean") waits(w); if (folder && !same(folder, disk())) go(folder, { focus: !typing() }); if (typeof typed === "string" && saves()) early(typed); if (words) say(words); facts();
});

// ---------- start ----------
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const dressed = keepDressing().then((d) => { settings = { ...d.settings() }; });
const [first] = await Promise.all([call("chooser_start"), Promise.race([dressed, wait(500)]), call("folder_places").then((p) => learn(places = p)).catch(() => {}), Promise.race([findPack(), wait(300)]), Promise.race([call("tags_get").then(setTags).catch(() => {}), wait(200)])]);
ask = { types: [], at: 0, name: "", several: false, more: false, hides: false, waits: false, program: "", ...first }; root.dataset.kind = ask.kind; hidden = !!settings.finder_hidden;
if (!VIEWS.includes(keep.view)) keep.view = VIEWS.includes(settings.finder_view) ? settings.finder_view : "icons";
const usual = [ask.button, "Open", "Save", "Save As", "Select Folder"]; document.title = ask.title || ask.button;
$("message").textContent = usual.some((w) => w?.toLowerCase() === ask.title.toLowerCase()) ? "" : ask.title; if (!$("message").textContent) sheet.setAttribute("aria-label", document.title);
$("ok").textContent = $("ok").title = ask.button; $("fields").hidden = !saves(); $("extra").hidden = !ask.more; $("kinds").hidden = ask.types.length < 2; if (!saves()) { $("ends").prepend($("kinds")); $("type-label").textContent = "Files of type:"; } if (ask.types.length) showType();
side.width(keep.width); fold(saves() && !keep.unfolded); showPlaces(); if (saves()) theirs(ask.name);
const last = keep.last[ask.program], docs = places?.favourites.find((p) => p.sign === "documents")?.path ?? "mac_into_pc:computer";
const began = go(ask.folder ?? last ?? docs, { focus: false }).then((ok) => ok === false && !same(t.path, docs) ? go(docs, { focus: false }) : ok);
await fit(); await Promise.race([began, wait(300)]);   // a slow folder shows its window first
saves() ? stem() : views.focus();
if (live) { await hears; await Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), wait(120)]); call("chooser_drawn").catch(() => {}); }
else window.__chooser = { t, ask, keep, go, press, sel, views, waits };   // for the scripts that test the page

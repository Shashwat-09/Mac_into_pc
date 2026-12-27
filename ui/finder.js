// Finder: tabs, ways and commands. What is in the folder is drawn by finder/views.js.
import { live, call, on, drawn, keepDressing, iconUrl, thumbUrl, sharp as px } from "./bridge.js";
import "./window.js";
import { sideKeys } from "./sidekeys.js";
import { paint } from "./icons.js";
import { createViews } from "./finder/views.js";
import { createSide, signOf, tagOf } from "./finder/side.js";
import { createTabs, createFoot, bytes, count } from "./finder/bar.js";
import { el, sign, openMenu, closeMenu, menuOpen } from "./finder/menu.js";
import { SHARED, diskOf } from "./finder/select.js";
import { findPack, folderIcon, isDrive, learn, lineSign } from "./finder/folders.js";

const sample = live ? null : await import("./finder/sample.js");
const $ = (id) => document.getElementById(id), root = document.documentElement, content = $("content");
if (!live) { const b = new URLSearchParams(location.search).get("behind"); if (b) root.style.background = b; }
paint(); for (const b of document.querySelectorAll("[data-line]")) b.append(lineSign(b.dataset.line));
const mini = (name) => { const s = lineSign(name); s.classList.add("mini"); if (name === "both") s.classList.add("two"); return s; };
$("sort").append(mini("small"));

// ---------- what is remembered ----------
const VIEWS = ["icons", "list", "columns", "gallery"], BY = { name: "Name", modified: "Date Modified", created: "Date Created", size: "Size", kind: "Kind" };
const keep = { v: 8, by: "name", down: false, group: false, size: 64, path: true, status: false, side: true, width: 160, preview: false, about: true, pane: 300 };
try {
  const had = JSON.parse(localStorage.getItem("finder") ?? "{}");
  // Kept by an older look: what was only the start then. A width that somebody has chosen stays.
  if (had.v !== 8) { if (had.v !== 7) delete had.status; if (had.width === (had.v === 7 ? 180 : 200)) delete had.width; }
  for (const k in keep) if (typeof had[k] === typeof keep[k]) keep[k] = had[k]; keep.v = 8; if (!(keep.by in BY)) keep.by = "name";
} catch { /* the first time, or no storage */ }
const save = (patch) => { Object.assign(keep, patch); try { localStorage.setItem("finder", JSON.stringify(keep)); } catch { /* then only for this window */ } };
let settings = {};
const setting = (patch) => { Object.assign(settings, patch); call("set_settings", { patch }).catch(fail); };

// ---------- the quiet line at the foot ----------
let sayEnd = 0;
function say(text) { const p = $("say"); clearTimeout(sayEnd); p.hidden = false; p.textContent = text; sayEnd = setTimeout(() => { p.hidden = true; p.textContent = ""; }, 6000); }
const why = (e, or = "That did not work. Try again.") => typeof e === "string" && e ? e : or;
/** An empty error: the person said no in a question of Windows, and knows it. */
function fail(e) { if (e !== "") say(why(e)); }

// ---------- pictures ----------
// An edited photo has a new date and so a new address.
const icon = (e, size) => e.is_dir ? folderIcon(e, size) : live || isApp(e.path) ? iconUrl(e.path, px(size)) : sample.sampleIcon(e);
// The large one of the gallery may be larger than any icon.
const thumb = (e, size) => live ? `${thumbUrl(e.path, size > 512 ? Math.min(2048, Math.round(size * devicePixelRatio)) : px(size))}&v=${e.modified}` : sample.samplePicture(e) ?? sample.sampleIcon(e);

// ---------- tabs ----------
const tabs = []; let now = null, pack = 0;
const norm = (p) => (p ?? "").replace(/\\+$/, "").toLowerCase(), same = (a, b) => norm(a) === norm(b), own = (p) => p.startsWith("mac_into_pc:");
/** Lists of ours into which nothing can be put. Shared is a folder of the disk. */
const closed = (p) => own(p) && p !== SHARED;
const lastOf = (p) => p.replace(/\\+$/, "").split("\\").pop() || p, parentOf = (p) => p.replace(/\\+$/, "").replace(/\\[^\\]*$/, "");
const NAMES = { "mac_into_pc:recents": "Recents", "mac_into_pc:computer": "This PC", "mac_into_pc:trash": "Trash", "mac_into_pc:apps": "Applications", "mac_into_pc:shared": "Shared" }, nameOf = (p) => NAMES[p] ?? tagOf(p) ?? lastOf(p);
/** What the person sees as chosen. While another folder is on its way nothing is: what still shows belongs to the old one. */
const sel = (t = now) => t.failed || t.waiting ? [] : t.views.selected();
const inBin = () => now.folder?.path === "mac_into_pc:trash", isApp = (p) => /^shell:/i.test(p);

/** Folders that the views read themselves: columns, and folders opened in the list. The answer is kept for the foot and the title. */
function ask(t, path) {
  const k = norm(path), job = { path, folder: t.asks.get(k)?.folder ?? null }; t.asks.delete(k); t.asks.set(k, job);
  const end = (f) => { if (t.asks.get(k) !== job) return; job.folder = f; if (t.deep && same(t.deep, path)) deeper(t); };
  return job.done = call("folder_list", { path, hidden: !!settings.finder_hidden }).then((f) => { end(f); return f; }, (e) => { end(null); throw e; });
}
/** The folder that new things belong to: in columns the deepest open one, else the one that is shown. */
function here(t = now) {
  const f = t.folder; if (!f || !t.deep || t.query) return f;
  return t.asks.get(norm(t.deep))?.folder ?? { path: t.deep, name: lastOf(t.deep), crumbs: [...f.crumbs, ...(own(f.path) ? [] : between(f, { path: t.deep })), { name: lastOf(t.deep), path: t.deep }], items: null, free: f.free, writable: true };
}
/** The title and everything else of the frame after the deepest folder changed, or was read. */
function deeper(t) { if (t.folder && !t.query && !t.failed) t.title = here(t).name; if (t === now && !t.waiting) { watch(); draw(); } }

function addTab(path, { select, front = true } = {}) {
  const host = el("div", "tabhost behind"); host.inert = true; content.append(host);
  const t = { path, title: nameOf(path), deep: null, asks: new Map(), history: [], at: -1, view: VIEWS.includes(settings.finder_view) ? settings.finder_view : "icons", findView: "list", sort: { by: keep.by, down: keep.down }, group: keep.group, folder: null, host, turn: 0, re: 0, waiting: false, failed: null, stale: false, query: "", found: null, moved: false, chose: 0, lent: [], wish: null, binning: null };
  host.addEventListener("finder-at", (e) => { if (t.waiting) return; const p = e.detail?.path; t.deep = p && t.folder && !same(p, t.folder.path) ? p : null; deeper(t); });
  t.views = createViews(host, {
    open: (e, how = {}) => openEntry(t, e, how), changed: () => { if (!t.ours && byHand()) t.chose++; if (t !== now) return; if (menuFor && !menuFor()) closeMenu(); facts(); }, menu: (list, x, y) => list.length ? itemMenu(list, { x, y }) : groundMenu({ x, y }),
    rename: (e, name) => work("rename", [e.path], { name, tab: t }), sort: (by, down) => sortBy(by, down), quicklook: (e) => preview(e), busy: () => say("This item is still being changed. Try again in a moment."),
    drag: (paths) => paths.some(isApp) || (t === now && inBin()) ? Promise.resolve("none") : call("file_drag", { paths }).then((r) => { if (r === "move") reload(t); return r; }, (e) => { fail(e); return "none"; }),
    drop, aimed, springs, list: (path) => ask(t, path), icon, thumb, dropState: null, paneW: (pane) => save({ pane }),
    tags: tagsOf, info: (path) => call("file_info", { path }), canTag: (list) => canTag(paths(list)), tagMenu: (list, at) => openMenu(tagRows(list), at, "Tags"),
    more: (list, at) => sel().length ? itemMenu(sel(), at) : groundMenu(at), canMark: (list) => list.length === 1 && list[0].kind === "image" && !list[0].online_only && !inBin(), mark: markup,
  });
  host.addEventListener("scroll", (e) => { t.moved = e.target.scrollTop > 0; if (t === now) document.querySelector("main").classList.toggle("moved", t.moved); }, { capture: true, passive: true });
  const at = now ? tabs.indexOf(now) + 1 : 0; tabs.splice(at, 0, t);
  if (front || !now) pick(t, false);
  go(path, { tab: t, select }); return t;
}
function pick(t, fresh = true) {
  if (t === now) return content.contains(document.activeElement) || t.views.focus();
  if (now) { undrag(); now.host.classList.add("behind"); now.host.inert = true; }
  closeMenu(false); now = t; t.host.classList.remove("behind"); t.host.inert = t.waiting;
  watch(); draw(); search.show(t.query); if (fresh) { if (t.folder) reload(t); t.views.focus(); }
  rehang();
}
function closeTab(t = now) {
  if (tabs.length < 2) return win("close");
  const at = tabs.indexOf(t); tabs.splice(at, 1); t.turn++; t.re++; clearTimeout(t.slow); clearTimeout(t.findSoon); unwish(t); free(t);
  if (t === now) pick(tabs[Math.min(at, tabs.length - 1)]); else draw();
  t.views.stop(); t.host.remove();
}
const nextTab = (d) => pick(tabs[(tabs.indexOf(now) + d + tabs.length) % tabs.length]);

// ---------- going somewhere ----------
/** The last place asked for wins: an answer with an old number is thrown away. */
async function go(path, { tab = now, newTab = false, select = null, push = true } = {}) {
  if (!path) return;
  if (newTab) return void addTab(path, { select });
  if (push) {
    if (tab.waiting && tab.at > 0) tab.history.splice(tab.at--);   // never seen, so there is nothing to go back to
    if (!same(tab.history[tab.at], path)) { tab.history.splice(tab.at + 1); tab.history.push(path); tab.at = tab.history.length - 1; }
  }
  if (tab === now) { closeMenu(false); undrag(); }
  unwish(tab); const my = ++tab.turn, stay = tab.folder && !tab.failed && same(tab.folder.path, path);
  stopFind(tab); tab.path = path; tab.place = own(path) ? path : null; tab.waiting = true; tab.host.inert = true; if (!stay) tab.title = nameOf(path);
  if (tab === now) { search.show(""); draw(); }
  clearTimeout(tab.slow); tab.slow = setTimeout(() => { if (my !== tab.turn) return; tab.isSlow = true; tab.host.classList.add("slow"); if (tab === now) $("wait").hidden = false; }, 250);
  let folder = null, failed = null;
  try { folder = await call("folder_list", { path, hidden: !!settings.finder_hidden }); } catch (e) { failed = why(e, "This folder cannot be shown."); }
  if (my !== tab.turn) return;
  clearTimeout(tab.slow); tab.isSlow = tab.waiting = false; tab.host.classList.remove("slow"); tab.failed = failed; tab.host.classList.toggle("failed", !!failed);
  if (!tab.stale) free(tab);
  if (failed || !stay) { tab.deep = null; tab.asks.clear(); tab.lent = []; }
  if (failed) { tab.folder = null; tab.title = nameOf(path); }
  else { tab.folder = folder; tab.path = folder.path; tab.title = folder.name; tab.moved = stay && tab.moved; put(tab, { keep: !!stay, select: select ? [select].flat() : null }); tab.title = here(tab).name; }
  if (tab !== now) return draw();
  tab.host.inert = !!failed; watch(); draw(); rehang();
  if (atFiles() || $("nothing").contains(document.activeElement)) failed ? $("nothing").querySelector("button").focus() : tab.views.focus();
  if (tab.stale) reload(tab);
}
/** Gives the views what to show: the folder, or what the search found in it. */
function put(t, { keep: stay = false, select = null, removed = null } = {}) {
  let { folder } = t, view = t.view;
  if (t.query) {
    const q = t.query.toLowerCase(), here = folder.items.filter((e) => e.name.toLowerCase().includes(q)), seen = new Set(here.map((e) => norm(e.path)));
    const under = (e) => { if (isApp(e.path) || folder.path === "mac_into_pc:trash") return folder.name; const up = parentOf(e.path), base = norm(folder.path); return norm(up).startsWith(base) ? [folder.name, ...up.slice(folder.path.replace(/\\+$/, "").length).split("\\").filter(Boolean)].join(" \u203a ") : up.split("\\").join(" \u203a "); };
    folder = { ...folder, items: [...here, ...(t.found ?? []).filter((e) => !seen.has(norm(e.path)))].map((e) => ({ ...e, second: under(e) })) }; view = t.findView;
  }
  t.shown = folder;
  t.views.show(folder, { view, sort: { ...t.sort }, group: t.group, size: keep.size, preview: keep.preview, about: keep.about, paneW: keep.pane, keep: stay, ...(removed ? { removed } : {}), select: select ?? [], found: !!t.query, h24: !!settings.clock24 });
}
/** The same folder again. While the user writes a name or the page is hidden it waits. `force`: asked for by hand or by a command that is done. */
async function reload(t = now, { force = false } = {}) {
  if (t.waiting || document.hidden) { t.stale = true; return; }
  if (writes(t)) { t.stale = true; unwish(t); return; }
  if (!force && t.binning && same(t.folder?.path, t.binning.path)) { t.stale = true; return; }   // the command itself reads the folder again, and knows what went
  t.stale = false;   // before anything is asked: what changes from here on counts as new
  if (t.failed) return go(t.path, { tab: t, push: false });
  if (!t.folder) return;
  const turn = t.turn, my = ++t.re;
  try {
    const folder = await call("folder_list", { path: t.folder.path, hidden: !!settings.finder_hidden });
    if (turn !== t.turn || my !== t.re) return;
    // Whichever reading comes first after a command uses its result, not only the one that the command asked for.
    const w = t.wish, ok = !!w?.may(); if (w && !ok) unwish(t);
    t.folder = folder; ours(t, () => put(t, { keep: true, select: ok && w.select.length ? w.select : null, removed: ok ? w.removed : null }));
    free(t); if (ok) grant(t, w); if (t === now) facts();
  } catch (e) { if (turn === t.turn && my === t.re) { t.failed = why(e, "This folder cannot be shown."); t.folder = null; t.host.classList.add("failed"); t.host.inert = true; unwish(t); free(t); if (t === now) draw(); } }
}
const writes = (t) => { const a = document.activeElement; return t.host.contains(a) && a.matches("input, textarea, [contenteditable]"); };
/** What the frame chooses by itself is not a choice of the person. */
function ours(t, f) { t.ours = true; try { f(); } finally { t.ours = false; } }
/** The result of a command that waits to be chosen: { select, removed, may, end }. It stays until a reading of the folder has used it. */
function unwish(t, chosen = false) { const w = t.wish; t.wish = null; w?.end(chosen); }
async function grant(t, w) {
  const has = () => { const is = paths(sel(t)); return w.select.some((p) => is.some((q) => same(p, q))); };
  // What is new may be in another column: it can be chosen once that column was read again, by its newest reading.
  if (w.select.length && !has()) for (let job; job = t.asks.get(norm(parentOf(w.select[0])));) {
    await job.done.catch(() => {}); await new Promise((r) => setTimeout(r));
    if (t.wish !== w) return; if (!w.may()) return unwish(t);
    if (t.asks.get(norm(job.path)) !== job) continue;
    ours(t, () => t.views.select(w.select)); break;
  }
  if (w.select.length && !has()) return;   // not in this reading: perhaps in the next one
  t.lent = paths(sel(t)); unwish(t, w.select.length > 0); if (t === now) facts();
}
content.addEventListener("focusout", () => setTimeout(() => { if (now?.stale) reload(); }));
document.addEventListener("visibilitychange", () => { if (!document.hidden && now?.stale) reload(); });
const back = (d) => { const to = now.at + d; if (to < 0 || to >= now.history.length) return; const from = now.path; now.at = to; go(now.history[to], { push: false, select: same(parentOf(from), now.history[to]) ? from : null }); };
function up() {
  // In columns one column to the left.
  if (now.deep && now.folder) { const p = parentOf(now.deep); return isDrive(now.deep) || same(p, now.folder.path) || now.folder.items.some((e) => same(e.path, now.deep)) ? put(now) : now.views.select([p]); }
  const p = now.folder ? now.folder.parent : !own(now.path) && !isDrive(now.path) ? parentOf(now.path) : null; if (p) go(p, { select: now.path }); else if (isDrive(now.path)) go("mac_into_pc:computer");
}
let watched = null;
let soon = 0;
/** Also names the window. `also`: the other open columns, or folders opened in the list. */
function watch() {
  clearTimeout(soon); const tell = () => {
    const h = here(), path = h?.path ?? null, also = !h ? [] : now.deep ? [now.folder.path, ...between(now.folder, { path: now.deep }).map((c) => c.path)].slice(-16) : now.view === "list" ? [...now.asks.values()].slice(-16).map((j) => j.path) : [], k = JSON.stringify([path, also]);
    if (k === watched) return; watched = k; call("folder_watch", { path, also }).catch(() => { if (watched === k) watched = null; });
  };
  now.deep ? soon = setTimeout(tell, 120) : tell();   // an arrow key held down passes many folders
}

// ---------- what the frame shows ----------
const HELP = [[/name and a password/i, "Then try again here."], [/not ready/i, "Wait a moment or put a disc in, then try again."], [/not a folder|no such folder|not the name|too long/i, "Go back or choose another place."], [/not answer/i, "Check the connection, then try again."], [/access|permi/i, "An administrator of this PC can give you access to it."], [/connect|offline|reach/i, "Connect it and try again."], [/not there|gone|exist|found/i, "It was moved, renamed or deleted. Go back or choose another place."]];
const side = createSide($("side"), { go, eject: (p) => eject(p), menu: placeMenu, width: (width) => save({ width }) });
const strip = createTabs($("tabs"), { pick, close: closeTab, add: () => DO["new-tab"](), menu: (t, x, y) => openMenu([{ label: "New Tab", key: "Ctrl+T", run: DO["new-tab"] }, { label: "Close Tab", run: () => closeTab(t) }, { label: "Close Other Tabs", off: tabs.length < 2, run: () => { for (const o of [...tabs]) if (o !== t) closeTab(o); } }, null, { label: "Move Tab to New Window", run: () => call("finder_open", { path: t.path }).then(() => closeTab(t), fail) }], { x, y }, "Tab") });
const foot = createFoot($("foot"), { sign: signOf, go: (path, c) => c.file ? openEntry(now, c.file, {}) : go(path), menu: (c, x, y) => c.file ? itemMenu([c.file], { x, y }) : placeMenu(c, x, y) });
/** Everything about the present tab. */
function draw() {
  strip.show(tabs, now); $("title").textContent = $("title").title = now.title; document.title = now.title; badge();
  $("back").disabled = now.at < 1; $("forward").disabled = now.at >= now.history.length - 1; $("wait").hidden = !now.isSlow;
  side.here(now.place ?? now.path); document.querySelector("main").classList.toggle("moved", now.moved && !now.failed);
  const none = $("nothing"); none.hidden = !now.failed;
  if (now.failed) { none.children[0].textContent = now.failed; none.children[1].textContent = HELP.find(([r]) => r.test(now.failed))?.[1] ?? "Try again, or choose another place."; }
  marks(); facts(); greyed();
}
/** The small picture before the title. */
let badgeFor = "";
function badge() {
  const h = here(), p = now.waiting || !h ? now.path : h.path, k = now.query ? "" : JSON.stringify([p, h?.name, pack]); if (k === badgeFor) return; badgeFor = k;
  if (now.query) return $("mark").replaceChildren();
  const place = signOf(now.place ?? p), im = el("img"); if (place) return $("mark").replaceChildren(place);
  im.alt = ""; im.draggable = false; im.width = im.height = 16; im.src = folderIcon({ path: p, name: h?.name ?? lastOf(p) }, 16); $("mark").replaceChildren(im);
}
const viewKeys = [...$("views").querySelectorAll("button")];
function marks() {
  const view = now.query ? now.findView : now.view;
  for (const b of viewKeys) { const is = b.dataset.view === view; b.setAttribute("aria-checked", is); b.tabIndex = is ? 0 : -1; }
  $("view").replaceChildren(sign({ icons: "grid", list: "list", columns: "columns", gallery: "gallery" }[view]), mini("both")); $("size").hidden = view !== "icons";
  $("foot").classList.toggle("no-path", !keep.path); $("foot").classList.toggle("no-status", !keep.status);
}
/** The folders from the shown one down to something deeper in it: a result of the search, a file in an opened folder. */
function between(f, e) {
  const base = f.path.replace(/\\+$/, ""), up = parentOf(e.path); if (own(f.path) || !norm(up).startsWith(norm(base) + "\\")) return [];
  let path = base; return up.slice(base.length + 1).split("\\").map((name) => ({ name, path: path += "\\" + name }));
}
function facts() {
  const f = here(), list = f && !now.waiting ? sel().filter((e) => !same(e.path, f.path)) : [], held = f && (now.query ? now.shown : f).items, n = held?.length ?? 0, crumbs = f?.crumbs ?? [];
  foot.crumbs(list.length === 1 ? [...crumbs, ...between(f, list[0]), { name: list[0].name, path: list[0].path, icon: icon(list[0], 16), file: list[0] }] : crumbs);
  // Only a number that is known and fits is told: a column may still be loading, and folders opened in the list hold more.
  const chosen = held && n >= list.length ? `${list.length} of ${n.toLocaleString("en")} selected` : `${list.length.toLocaleString("en")} selected`, all = !held ? "" : now.query ? `${count(n)} found` : f?.more ? `More than ${count(n)}` : count(n);
  const said = !f ? "" : list.length ? chosen : all;
  foot.facts(said, f?.free != null ? `${said ? ", " : ""}${bytes(f.free)} available` : "");
  $("share").disabled = !list.length || inBin() || list.some((e) => isApp(e.path)); $("tag").disabled = !canTag(paths(list));
}

// ---------- search ----------
const stopFind = (t) => { clearTimeout(t.findSoon); if (t.found && t.folder) call("folder_find", { path: t.folder.path, q: "" }).catch(() => {});   // ends one that still runs
  t.query = ""; t.found = null; t.findTurn = (t.findTurn ?? 0) + 1; };
/** A wide window has room for the whole field, and then it is always there. */
let wide = false;
new ResizeObserver(([e]) => { const now = e.contentRect.width >= 960; if (now === wide) return; wide = now; $("find").classList.toggle("wide", now); search.show($("q").value); }).observe(document.querySelector("main"));
const search = {
  show(text) { const q = $("q"), open = wide || !!text || document.activeElement === q; if (q.value !== text) q.value = text; $("find").classList.toggle("open", open); q.hidden = !open; $("clear").hidden = !text; },
  open() { $("find").classList.add("open"); $("q").hidden = false; $("q").focus(); $("q").select(); },
  set(text) {
    const t = now, q = text.trim(), was = t.query; $("clear").hidden = !text; if (q === was) return;
    if (!q) { stopFind(t); if (t.folder && !t.waiting) put(t); t.title = t.folder?.name ?? t.title; draw(); return; }
    if (!t.folder || t.waiting) return;
    clearTimeout(t.findSoon); const my = t.findTurn = (t.findTurn ?? 0) + 1, turn = t.turn; t.query = q;
    // What was found before and still fits stays, so that the list does not jump.
    t.found = (t.found ?? []).filter((e) => e.name.toLowerCase().includes(q.toLowerCase())); if (!was) t.findView = "list";
    t.title = `Searching \u201c${t.folder.name}\u201d`; put(t); draw();
    t.findSoon = setTimeout(async () => {
      try { const found = await call("folder_find", { path: t.folder.path, q }); if (my !== t.findTurn || turn !== t.turn) return; t.found = found; put(t, { keep: true }); if (t === now) facts(); }
      catch (e) { if (my === t.findTurn && turn === t.turn) fail(e); }
    }, 300);
  },
  end() { $("q").value = ""; this.set(""); $("q").blur(); this.show(""); now.views.focus(); },
};
$("look").addEventListener("click", () => search.open()); $("clear").addEventListener("click", () => search.end());
$("q").addEventListener("input", () => search.set($("q").value)); $("q").addEventListener("blur", () => search.show(now.query && $("q").value));
$("q").addEventListener("keydown", (e) => { if (e.isComposing) return; if (e.key === "Escape") { e.preventDefault(); search.end(); } else if ((e.key === "ArrowDown" || e.key === "Enter") && !e.ctrlKey && !e.altKey && !e.shiftKey) { e.preventDefault(); now.views.focus(); if ($("q").value.trim() && !now.waiting && !sel().length && now.shown?.items.length) now.views.key(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown" })); } e.stopPropagation(); });

// ---------- work with files ----------
const CHANGES = new Set(["drop", "trash", "rename", "new-folder", "duplicate", "clip-paste", "undo", "compress", "shortcut", "put-back", "empty-trash"]);
const NOT_IN_BIN = new Set(["duplicate", "clip-copy", "clip-cut", "compress", "shortcut", "open-with"]);
/** The keyboard is in the files (or nowhere, which counts as there). */
const atFiles = () => { const a = document.activeElement; return !a || a === document.body || content.contains(a); };
const typingIn = (e = document.activeElement) => !!e?.matches?.("input:not([type=range]), textarea, [contenteditable]");
const alike = (a, b) => a.length === b.length && a.every((p) => b.includes(p));
// `chose` of a tab is one higher for everything the person does. A press anywhere is something, and so is a key, except those that
// can only belong to the command itself: one held down, one that only goes with others, and Delete, which picks nothing.
const byHand = () => /^(pointer|mouse|key|click)/.test(window.event?.type ?? "");
const acts = () => { if (now) now.chose++; };
addEventListener("pointerdown", acts, true); addEventListener("input", acts, true);
addEventListener("keydown", (e) => { if (!e.repeat && !["Control", "Shift", "Alt", "AltGraph", "Meta", "CapsLock", "Delete", "Backspace"].includes(e.key)) acts(); }, true);
/** The result of a command waits for a reading of the folder, but not for ever. */
function wishFor(t, w) { unwish(t); t.wish = w; setTimeout(() => { if (t.wish === w) unwish(t); }, LATEST); }
/** Files that a command is changing. They stay here until the folder was read again: before that the old path is still on the screen. */
const busy = new Map();
const letGo = (held) => { for (const p of held.list) if (busy.get(p) === held) busy.delete(p); clearTimeout(held.timer); };
function hold(list) { const held = { list: list.map(norm) }; for (const p of held.list) busy.set(p, held); held.timer = setTimeout(letGo, 60000, held); return held; }
/** The command has answered; its files are free after the next reading. A drive that never answers does not keep them for good. */
function answered(t, held) { clearTimeout(held.timer); held.timer = setTimeout(letGo, 15000, held); (t.held ??= []).push(held); }
function free(t) { for (const h of t.held ?? []) letGo(h); t.held = []; }
const SETTLES = new Set(["trash", "rename", "drop", "put-back"]), WAIT = 3000, LATEST = 6000;
/** Whether the result of a command that starts now may be chosen later: only while the person has done nothing else. Else the
 *  next Delete would hit a file that nobody picked. */
function watchChoice(t, what, list) {
  const turn = t.turn, was = paths(sel(t)), hand = t.chose, aboutChosen = !["drop", "clip-paste", "new-folder", "undo"].includes(what);
  // A name finished by a click on another file: that click is the choice.
  if (aboutChosen && !alike(was, list)) return () => false;
  return () => t === now && t.turn === turn && !t.waiting && !t.failed && t.chose === hand && !writes(t) && paths(sel(t)).every((p) => was.includes(p) || t.lent.includes(p));
}
/** One command. Fails with the sentence after it was shown. What came back is chosen when `watchChoice` allows it; `made.chosen` tells. */
async function work(what, list, { to = null, name = null, tab = now } = {}) {
  const no = list.some(isApp) && what !== "open" ? "This cannot be done with an application here." : tab === now && inBin() && NOT_IN_BIN.has(what) ? "Put this item back first." : null;
  if (no) { say(no); throw no; }
  if ((CHANGES.has(what) || what === "clip-cut") && list.some((p) => busy.has(norm(p)))) { const e = "This item is still being changed. Try again in a moment."; say(e); throw e; }
  const at = tab.folder?.path, may = watchChoice(tab, what, list), held = hold(SETTLES.has(what) ? list : []); let made, bin = null;
  // While files go to the Trash the folder is not read, so that the choice can move on to the neighbour. Not for long: the answer may never come.
  if (what === "trash") { bin = tab.binning = { path: at }; bin.timer = setTimeout(() => { if (tab.binning === bin) { tab.binning = null; if (!tab.stale) return; if (may()) wishFor(tab, { select: [], removed: list, may, end() {} }); reload(tab); } }, WAIT); }
  const binned = () => { if (bin) { clearTimeout(bin.timer); if (tab.binning === bin) tab.binning = null; } };
  try { made = [...await call("file_do", { what, paths: list, to, name }) ?? []]; }
  catch (e) { binned(); fail(e); if (tabs.includes(tab)) { answered(tab, held); if (CHANGES.has(what)) reload(tab); } else letGo(held); throw e; }
  binned(); made.chosen = false;
  if (!CHANGES.has(what) || !tabs.includes(tab)) { letGo(held); return made; }
  answered(tab, held);
  if (what === "rename" && made[0] && same(list[0], at) && same(tab.folder?.path, at) && !tab.waiting) { await go(made[0], { tab, push: false }); return made; }   // the shown folder itself
  // What the search found is not read again: put it right by hand.
  if (tab.found && (what === "trash" || what === "rename")) tab.found = tab.found.flatMap((e) => !list.includes(e.path) ? [e] : what === "rename" && made[0] ? [{ ...e, path: made[0], name: lastOf(made[0]) }] : []);
  if (!same(tab.folder?.path, at)) { if (!tab.waiting) letGo(held); }
  else {
    const mine = made.filter((p) => tab.query || to === at || same(parentOf(p), tab.folder && diskOf(tab.folder) || at) || tab.asks.has(norm(parentOf(p)))); let used = null;
    if ((mine.length || what === "trash") && may()) used = new Promise((end) => wishFor(tab, { select: mine, removed: what === "trash" ? list : null, may, end }));
    const read = reload(tab, { force: true }); made.chosen = used ? await used : (await read, false);
  }
  if (what === "undo" && !made.chosen) say(made.length ? `Undone in \u201c${nameOf(parentOf(made[0]))}\u201d.` : "Undone.");
  return made;
}
const quiet = (...a) => work(...a).catch(() => null), paths = (list = sel()) => list.map((e) => e.path);
const some = (what, list = sel(), more) => { if (list.length) return quiet(what, paths(list), more); };
/** Drops of the views and of the frame end here. `force`: "copy" with Ctrl, "move" with Shift, else "": the engine compares the drives. */
function drop(from, to, force = "") {
  from = (from ?? []).filter((p) => !same(p, to) && !norm(to).startsWith(norm(p) + "\\")); const none = () => { say("Nothing was moved."); return Promise.resolve(); };
  if (!from.length || !to) return none();
  if (to === "mac_into_pc:trash") return quiet("trash", from);
  if (tagOf(to)) return canTag(from) ? giveTag(from, tagOf(to), true) : none();
  if (closed(to)) { say("Files cannot be put here."); return Promise.resolve(); }
  if (force !== "copy") from = from.filter((p) => !same(parentOf(p), to));
  return from.length ? quiet("drop", from, { to, name: force }) : none();
}
function openEntry(t, e, { newTab, newWindow } = {}) {
  if (t.folder?.path === "mac_into_pc:trash") return say("Put this item back first, then open it.");
  if (!e.is_dir) return quiet("open", [e.path]);
  if (newWindow) return call("finder_open", { path: e.path }).catch(fail);
  return go(e.path, { tab: t, newTab });
}
const preview = (e = sel()[0]) => { if (e && !isApp(e.path)) call("quicklook", { path: e.path }).catch(fail); };
async function eject(path) { const at = tabs.filter((t) => norm(t.path).startsWith(norm(path))); if (await quiet("eject", [path])) { for (const t of at) go("mac_into_pc:computer", { tab: t }); places(); } }
async function newFolder() {
  const f = here(), t = now, root = t.folder?.path; if (!f || now.waiting) return;
  if (!f.writable || closed(f.path)) return say("A folder cannot be made here.");
  if (t.query) search.end();
  const made = await quiet("new-folder", [], { to: f.path }); if (made?.chosen && t === now && same(t.folder?.path, root)) t.views.startRename(made[0]);
}
/** Get Info is a small window of its own. */
const getInfo = (list) => { if (list.length) call("small_open", { what: "info", arg: { paths: list, ...(inBin() ? { binned: true, names: sel().map((e) => e.name) } : {}) } }).catch(fail); };   // in the bin the paths say nothing
/** Drawing on a picture: Windows has Paint for that. */
const markup = (e) => call("launch", { target: "mspaint.exe", args: `"${e.path}"` }).catch(fail);

// ---------- tags ----------
let tagNames = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"], tagged = new Map(), tagsNow = "", tagging = Promise.resolve();
function tagsOf(path) { return tagged.get(norm(path)) ?? []; }
const lent = (p) => /\\mac_into_pc-drop\\\d+-\d+\\/i.test(p);   // the second name of a file in an archive: it is there only until it is copied
const canTag = (list) => list.length > 0 && !inBin() && !list.some((p) => isApp(p) || own(p) || isDrive(p) || lent(p));
/** The list of all tags, from an answer or from the event. */
function setTags(t) {
  const k = JSON.stringify(t); if (!t || k === tagsNow) return; tagsNow = k;
  if (t.colors?.length) tagNames = t.colors;
  tagged = new Map(Object.entries(t.of ?? {}).map(([p, names]) => [norm(p), names])); showPlaces();
  for (const o of tabs) { o.views.tagged(); if (tagOf(o.folder?.path)) o === now ? reload(o) : o.stale = true; }
}
/** Gives or takes one tag and leaves the others. One wish after the other: each builds on what the last one left. */
function giveTag(list, name, on) {
  return tagging = tagging.then(async () => {
    const sets = new Map();
    for (const p of list) { const had = tagsOf(p); if (had.includes(name) === on) continue; const tags = on ? [...had, name] : had.filter((t) => t !== name), k = tags.join("\n"); sets.get(k)?.paths.push(p) ?? sets.set(k, { paths: [p], tags }); }
    for (const s of sets.values()) setTags(await call("tags_set", s));
  }).catch(fail);
}
const tagRows = (list) => tagNames.map((name) => { const on = list.every((e) => tagsOf(e.path).includes(name)); return { label: name, name, dot: name, on, run: () => giveTag(paths(list), name, !on) }; });
const win = (what) => call("finder_window", { what }).catch(fail);

// ---------- view, sort, bars ----------
function setView(v) { if (now.query) now.findView = v; else { now.view = v; now.deep = null; now.asks.clear(); if (settings.finder_view !== v) setting({ finder_view: v }); } const files = atFiles(); now.views.setView(v); deeper(now); if (files && !now.waiting && !now.failed) now.views.focus(); }
function sortBy(by, down = by === now.sort.by ? !now.sort.down : ["modified", "created", "size"].includes(by)) { now.sort = { by, down }; save({ by, down }); const files = atFiles(); again(); if (files && !now.waiting && !now.failed) now.views.focus(); }
const again = () => { if (now.folder && !now.waiting) put(now, { keep: true, select: paths() }); };
const slide = (r) => { r.value = keep.size; r.style.setProperty("--f", (keep.size - 32) / 96); };
function size(n) { n = Math.max(32, Math.min(128, n)); save({ size: n }); for (const t of tabs) t.views.setSize(n); for (const r of document.querySelectorAll(".range")) slide(r); }
function showSide(show) {
  root.classList.toggle("no-side", !show); $("slot").hidden = show;
  (show ? document.querySelector(".wtop") : $("slot")).append($("lights"));
}
const bar = (which) => { save({ [which]: !keep[which] }); marks(); };
/** Columns and gallery begin with the pane, the other two without. */
const paneKey = () => ["columns", "gallery"].includes(now.query ? now.findView : now.view) ? "about" : "preview";
function showPreview() { const k = paneKey(); save({ [k]: !keep[k] }); for (const t of tabs) if (t.folder && !t.waiting && !t.failed) put(t, { keep: true, select: paths(sel(t)) }); }
function hidden(v = !settings.finder_hidden) { setting({ finder_hidden: v }); for (const t of tabs) reload(t); }

// ---------- commands: the same for keys, menus and the menu bar ----------
const DO = {
  "new-window": () => call("finder_open", { path: here()?.path ?? now.path }).catch(fail), "new-tab": () => addTab(here()?.path ?? now.path), "close-tab": () => closeTab(), "next-tab": () => nextTab(1), "prev-tab": () => nextTab(-1), "close-window": () => win("close"), minimize: () => win("minimize"),
  open: () => { const l = sel(), files = l.filter((e) => !e.is_dir); if (l.length === 1) return openEntry(now, l[0]); if (files.length) quiet("open", paths(files)); for (const e of l.filter((x) => x.is_dir).slice(0, 12)) go(e.path, { newTab: true }); },
  "new-folder": newFolder, "get-info": () => { const l = sel(), f = here(); if (f && !l.some((e) => isApp(e.path)) && (l.length || diskOf(f))) getInfo(l.length ? paths(l) : [diskOf(f)]); },
  "to-bin": () => { if (!inBin()) return some("trash"); }, "as-icons": () => setView("icons"), "as-list": () => setView("list"), "as-columns": () => setView("columns"), "as-gallery": () => setView("gallery"),
  back: () => back(-1), forward: () => back(1), up, find: () => search.open(), undo: () => quiet("undo", []), copy: () => some("clip-copy"), cut: () => some("clip-cut"),
  paste: () => { const f = here(); if (!f || now.waiting) return; if (!f.writable || closed(f.path)) return say("Files cannot be put here."); return quiet("clip-paste", [], { to: f.path }); },
  "select-all": () => { if (now.shown && !now.failed && !now.waiting) now.views.selectAll(); }, duplicate: () => some("duplicate"),
  rename: () => { const l = sel(); if (l.length === 1 && !isDrive(l[0].path) && !inBin()) now.views.startRename(l[0].path); }, preview: () => preview(), sidebar: () => { save({ side: !keep.side }); showSide(keep.side); }, hidden: () => hidden(), "path-bar": () => bar("path"), "status-bar": () => bar("status"), "preview-pane": showPreview,
  reload: () => { places(); reload(now, { force: true }); }, bigger: () => size(keep.size + 16), smaller: () => size(keep.size - 16),
};
const KEYS = {
  "Enter": "rename", "F2": "rename", " ": "preview", "Delete": "to-bin", "F5": "reload", "Backspace": "back", "c+o": "open", "c+ArrowDown": "open", "c+ArrowUp": "up", "c+BracketLeft": "back", "c+BracketRight": "forward", "BrowserBack": "back", "BrowserForward": "forward",
  "a+ArrowLeft": "back", "a+ArrowRight": "forward", "a+ArrowUp": "up", "a+Enter": "get-info", "c+1": "as-icons", "c+2": "as-list", "c+3": "as-columns", "c+4": "as-gallery", "c+Delete": "to-bin", "c+Backspace": "to-bin", "c+s+n": "new-folder", "c+d": "duplicate", "c+i": "get-info",
  "c+s+Period": "hidden", "c+s+p": "preview-pane", "c+t": "new-tab", "c+w": "close-tab", "c+n": "new-window", "c+z": "undo", "c+c": "copy", "c+x": "cut", "c+v": "paste", "c+a": "select-all", "c+f": "find", "c+y": "preview", "c+r": "reload", "c+m": "minimize", "c+Tab": "next-tab", "c+s+Tab": "prev-tab", "c+Equal": "bigger", "c+s+Equal": "bigger", "c+NumpadAdd": "bigger", "c+Minus": "smaller", "c+NumpadSubtract": "smaller",
};
// These act on chosen files, so only while the keyboard is with the files.
const FILES = new Set(["rename", "open", "preview", "to-bin", "duplicate", "copy", "cut", "paste", "select-all", "get-info"]);
// Of the words of the menu bar these make sense while a text is written; what belongs to files does not.
const FREE = /^(as-|back$|forward$|up$|sidebar$|hidden$|path-bar$|status-bar$|preview-pane$|minimize$|close-window$)/;
const wordOf = (e) => { const m = (e.ctrlKey ? "c+" : "") + (e.altKey ? "a+" : "") + (e.shiftKey ? "s+" : ""); return KEYS[m + (e.key.length === 1 ? e.key.toLowerCase() : e.key)] ?? KEYS[m + e.code]; };
// From a text field only these reach the window; the rest belongs to the text.
const ALWAYS = new Set(["find", "new-tab", "close-tab", "new-window", "next-tab", "prev-tab", "reload"]), ONCE = new Set(["rename", "open", "new-tab", "new-window", "new-folder", "duplicate", "to-bin", "paste", "undo", "close-tab", "get-info", "preview", "hidden", "preview-pane"]);
document.addEventListener("keydown", (e) => {
  if (e.defaultPrevented || e.isComposing || menuOpen()) return;
  const t = e.target, typing = typingIn(t), inside = t === document.body || content.contains(t), press = (e.key === "Enter" || e.key === " ") && !e.ctrlKey && !e.altKey, word = e.getModifierState?.("AltGraph") ? null : wordOf(e);
  if (typing) { if (!word || !ALWAYS.has(word)) return; } else if (press && (!inside || t.closest?.("button"))) return;   // a button that has the focus
  if (inside && now.views.blind(e)) return e.preventDefault();
  if (word && !inside && (FILES.has(word) || e.key === "Backspace")) return e.preventDefault();
  if (word) { e.preventDefault(); if (!(e.repeat && ONCE.has(word))) DO[word](); return; }
  if (e.key === "Escape" && now.query) { e.preventDefault(); return search.end(); }
  if (inside && !now.waiting && !now.failed && now.views.key(e)) return e.preventDefault();
  if ((e.ctrlKey && /^[a-z]$/i.test(e.key) && !e.shiftKey) || e.key === "F3" || e.key === "F7") e.preventDefault();   // print, find and save of the browser
});
on("finder-do", (word) => {
  if (typeof word !== "string") return; closeMenu(false);
  if (word.startsWith("go:")) return go(word.slice(3));
  const f = document.activeElement, text = { copy: "copy", cut: "cut", paste: "paste", undo: "undo", "select-all": "selectAll" }[word];
  if (typingIn(f)) { if (text) document.execCommand(text); else if (ALWAYS.has(word) || FREE.test(word)) DO[word]?.(); return; }
  if (FILES.has(word) && !atFiles()) return;
  DO[word]?.();
});

// ---------- menus ----------
let menuFor = null;   // tells whether the open menu still speaks of what is chosen
/** Rows about chosen files. They act only while the same files are chosen; the menu closes when that changes. */
function aboutFiles(rows, list, at, label) {
  const t = now, turn = t.turn, was = paths(list), still = menuFor = () => t === now && t.turn === turn && !t.waiting && alike(paths(sel(t)), was);
  openMenu(rows.map((r) => r?.run ? { ...r, run: () => { if (still()) r.run(); } } : r), at, label, () => { if (menuFor === still) menuFor = null; });
}
const viewRows = () => [["icons", "as Icons", "grid", 1], ["list", "as List", "list", 2], ["columns", "as Columns", "columns", 3], ["gallery", "as Gallery", "gallery", 4]].map(([v, label, s, n]) => ({ label, sign: s, key: `Ctrl+${n}`, on: (now.query ? now.findView : now.view) === v, run: () => setView(v) }));
const plain = ({ sign, ...row }) => row;   // the Mac has signs in few menus only
const sortRows = () => [...Object.entries(BY).map(([by, label]) => ({ label, on: now.sort.by === by, run: () => sortBy(by, by === now.sort.by ? now.sort.down : undefined) })), null, { label: "Ascending", on: !now.sort.down, run: () => sortBy(now.sort.by, false) }, { label: "Descending", on: now.sort.down, run: () => sortBy(now.sort.by, true) }];
const groups = () => ({ label: "Use Groups", on: now.group, run: () => { now.group = !now.group; save({ group: now.group }); again(); } });
function itemMenu(list, at) {
  const one = list.length === 1 ? list[0] : null, dir = one?.is_dir, drive = one && isDrive(one.path), p = paths(list), do_ = (what, more) => () => quiet(what, p, more);
  if (p.some(isApp)) return aboutFiles([{ label: "Open", key: "Ctrl+O", run: () => one ? openEntry(now, one) : DO.open() }], list, at, one ? one.name : count(list.length));
  if (inBin()) return aboutFiles([{ label: "Put Back", run: do_("put-back") }, null, { label: "Get Info", key: "Ctrl+I", run: () => getInfo(p) }, { label: "Quick Look", off: !one, key: "Space", run: () => preview(one) }, null, { label: "Empty Trash\u2026", run: () => quiet("empty-trash", []) }], list, at, "Trash");
  aboutFiles([
    { label: "Open", key: "Ctrl+O", run: () => one ? openEntry(now, one) : DO.open() }, dir && { label: "Open in New Tab", run: () => go(one.path, { newTab: true }) }, dir && { label: "Open in New Window", run: () => openEntry(now, one, { newWindow: true }) },
    one && !dir && { label: "Open With\u2026", run: do_("open-with") }, now.query && one && { label: "Show in Enclosing Folder", run: () => go(parentOf(one.path), { select: one.path }) }, null,
    ...(drive ? [] : [{ label: "Move to Trash", sign: "bin", key: "Del", run: do_("trash") }, null]),
    { label: "Get Info", key: "Ctrl+I", run: () => getInfo(p) }, one && !drive && { label: "Rename\u2026", key: "Enter", run: () => now.views.startRename(one.path) },
    ...(drive ? [] : [{ label: "Compress", run: do_("compress") }, { label: "Duplicate", key: "Ctrl+D", run: do_("duplicate") }, { label: "Make Shortcut", run: do_("shortcut") }]),
    one && { label: "Quick Look", key: "Space", run: () => preview(one) }, { label: "Copy", key: "Ctrl+C", run: do_("clip-copy") }, null,
    ...(canTag(p) ? [{ tags: tagRows(list) }, { label: "Tags\u2026", sign: "tag", sub: tagRows(list) }, null] : []),
    { label: "More from Windows\u2026", run: do_("properties") },
  ].filter((r) => r !== false && r !== undefined && r !== ""), list, at, one ? one.name : count(list.length));
}
const short = (s) => { const a = [...s]; return a.length > 24 ? a.slice(0, 13).join("") + "\u2026" + a.slice(-8).join("") : s; };
function groundMenu(at) {
  const f = here(); if (!f) return; const p = diskOf(f), can = f.writable && !closed(f.path);
  if (inBin()) return openMenu([{ label: "Empty Trash\u2026", off: !now.folder.items.length, run: () => quiet("empty-trash", []) }, null, { label: "View", sub: viewRows().map(plain) }, { label: "Sort By", sub: sortRows() }], at, "Trash");
  openMenu([{ label: "New Folder", key: "Ctrl+Shift+N", off: !can, run: newFolder }, null, { label: "Get Info", key: "Ctrl+I", off: !p, run: () => getInfo([p]) }, null, { label: "Paste", key: "Ctrl+V", off: !can, run: DO.paste }, null, { label: "View", sub: viewRows().map(plain) }, groups(), { label: now.group ? "Group By" : "Sort By", sub: sortRows() }, { label: "Show View Options", run: () => optionsMenu(at) }, null, { label: "Open in Terminal", off: !p, run: () => quiet("terminal", [p]) }, { label: "More from Windows\u2026", off: !p, run: () => quiet("properties", [p]) }], at, f.name);
}
function placeMenu(p, x, y) {
  const e = { path: p.path, name: p.name, kind: "folder", type_name: "Folder", is_dir: true, size: null, fixed: own(p.path) || isDrive(p.path) }, ours = own(p.path);
  openMenu([{ label: "Open", run: () => go(p.path) }, { label: "Open in New Tab", run: () => go(p.path, { newTab: true }) }, { label: "Open in New Window", run: () => openEntry(now, e, { newWindow: true }) }, null, ...(p.sign === "trash" || p.path === "mac_into_pc:trash" ? [{ label: "Empty Trash\u2026", run: () => quiet("empty-trash", []) }] : []), ...(p.eject ? [{ label: `Eject \u201c${short(p.name)}\u201d`, name: short(p.name), run: () => eject(p.path) }] : []), { label: "Get Info", off: ours, run: () => getInfo([p.path]) }, null, { label: "More from Windows\u2026", off: ours, run: () => quiet("properties", [p.path]) }], { x, y }, p.name);
}
function sizer() {
  const box = el("label", "sizer"), r = el("input", "range"); r.type = "range"; r.min = 32; r.max = 128; r.step = 8; slide(r); r.setAttribute("aria-label", "Icon size"); r.addEventListener("input", () => size(+r.value)); box.append(el("span", "", "Icon Size"), r);
  return { node: box };
}
/** What can be shown or hidden, in the words of the Mac: the row says what a click does. */
const barRows = () => [["path", "Path Bar", "path-bar"], ["status", "Status Bar", "status-bar"], [paneKey(), "Preview", "preview-pane", "Ctrl+Shift+P"], ["side", "Sidebar", "sidebar"]].map(([k, name, word, key]) => ({ label: `${keep[k] ? "Hide" : "Show"} ${name}`, key, run: DO[word] }))
  .concat({ label: `${settings.finder_hidden ? "Hide" : "Show"} Hidden Files`, key: "Ctrl+Shift+.", run: () => hidden() });
const optionsMenu = (at) => openMenu([...viewRows().map(plain), null, groups(), { label: now.group ? "Group By" : "Sort By", sub: sortRows() }, null, sizer(), null, ...barRows()], at, "View options");
/** Ways to give files to somebody: into another program, or packed. */
function shareRows(list) {
  const p = paths(list), one = list.length === 1 && list[0];
  return [{ label: "Copy", sign: "copy", key: "Ctrl+C", run: () => quiet("clip-copy", p) }, one && !one.is_dir && { label: "Open With\u2026", sign: "apps", run: () => quiet("open-with", p) }, !p.some(isDrive) && { label: one ? `Compress \u201c${short(one.name)}\u201d` : `Compress ${count(p.length)}`, name: one && short(one.name), sign: "briefcase", run: () => quiet("compress", p) }].filter(Boolean);
}
function moreMenu() {
  const list = sel(), n = list.length, one = n === 1, app = list.some((e) => isApp(e.path)), f = here(), small = getComputedStyle($("share")).display === "none";
  aboutFiles([
    { label: "New Folder", key: "Ctrl+Shift+N", off: !f?.writable || closed(f.path), run: newFolder }, { label: "New Tab", key: "Ctrl+T", run: DO["new-tab"] }, null,
    { label: "Open", key: "Ctrl+O", off: !n, run: DO.open }, { label: "Quick Look", key: "Space", off: !one || app, run: () => preview() }, { label: "Get Info", key: "Ctrl+I", off: app || (!n && (!f || !diskOf(f))), run: DO["get-info"] }, ...(inBin() ? [{ label: "Empty Trash\u2026", off: !now.folder.items.length, run: () => quiet("empty-trash", []) }] : [{ label: "Move to Trash", key: "Del", off: !n || app, run: DO["to-bin"] }]), null,
    ...(small ? [{ label: "Share", off: $("share").disabled, sub: shareRows(list) }, { label: "Tags", off: $("tag").disabled, sub: tagRows(list) }, null] : []),
    sizer(), null, ...barRows(),
  ], list, $("more"), "Actions");
}

// ---------- the frame's own buttons ----------
$("close").addEventListener("click", () => win("close")); $("minimize").addEventListener("click", () => win("minimize")); $("zoom").addEventListener("click", (e) => win(e.altKey || e.shiftKey ? "full" : "zoom"));
$("back").addEventListener("click", () => back(-1)); $("forward").addEventListener("click", () => back(1));
for (const b of [$("back"), $("forward")]) b.addEventListener("contextmenu", (e) => { e.preventDefault(); e.stopPropagation(); const d = b.id === "back" ? -1 : 1, rows = []; for (let i = now.at + d; i >= 0 && i < now.history.length && rows.length < 15; i += d) { const steps = i - now.at; rows.push({ label: nameOf(now.history[i]), name: nameOf(now.history[i]), run: () => back(steps) }); } if (rows.length) openMenu(rows, b, "Places"); });
$("views").addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) setView(b.dataset.view); });
$("views").addEventListener("keydown", (e) => { const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (!d || e.ctrlKey || e.altKey) return; e.preventDefault(); e.stopPropagation(); const to = viewKeys[(viewKeys.indexOf(e.target.closest("button")) + d + 4) % 4]; setView(to.dataset.view); to.focus(); });
$("view").addEventListener("click", () => openMenu(viewRows(), $("view"), "View")); $("sort").addEventListener("click", () => openMenu([groups(), null, ...sortRows()], $("sort"), "Group and sort")); $("more").addEventListener("click", moreMenu);
$("share").addEventListener("click", () => { const l = sel(); if (l.length) aboutFiles(shareRows(l), l, $("share"), "Share"); }); $("tag").addEventListener("click", () => { const l = sel(); if (l.length) aboutFiles(tagRows(l), l, $("tag"), "Tags"); });
$("size").addEventListener("input", () => size(+$("size").value)); slide($("size"));
$("nothing").querySelector("button").addEventListener("click", () => go(now.path, { push: false }));
// Buttons of the frame leave the keyboard in the files, as on the Mac. A name being written is finished first.
document.addEventListener("mousedown", (e) => { const b = e.target.closest?.("button"); if (!b || content.contains(b) || b.closest(".pop-menu, #nothing")) return; e.preventDefault(); const f = document.activeElement; if (!f?.matches("input") || b.closest("#find")) return;
  // The search field shrinks when it is left, and the buttons beside it move: only with the click. A press that ends elsewhere has none, so it ends with the button of the mouse.
  if (f !== $("q")) return f.blur();
  const over = new AbortController(), leave = () => { if (!over.signal.aborted) { over.abort(); f.blur(); } }, once = { capture: true, signal: over.signal };
  addEventListener("click", leave, once); addEventListener("mouseup", () => setTimeout(leave), once); addEventListener("blur", (k) => { if (k.target === window) leave(); }, once); });
// Chosen files turn grey while the keyboard is somewhere else, and while another folder is on its way: no key acts on them then. An open menu is about them, so it changes nothing.
const greyed = () => { const a = document.activeElement; if (now?.waiting) content.classList.add("away"); else if (!a?.closest?.(".pop-menu")) content.classList.toggle("away", !document.hasFocus() || !atFiles()); };
for (const ev of ["focusin", "focusout"]) document.addEventListener(ev, () => queueMicrotask(greyed));
for (const ev of ["blur", "focus"]) addEventListener(ev, greyed);
// A second press on the bar zooms. Before Tauri hears it: its own answer needs a permission that we do not give.
addEventListener("mousedown", (e) => { if (e.button === 0 && e.detail === 2 && e.target.hasAttribute?.("data-tauri-drag-region")) { e.preventDefault(); e.stopImmediatePropagation(); win("zoom"); } }, true);
document.addEventListener("contextmenu", (e) => { if (!e.target.closest?.("input, textarea")) e.preventDefault(); });
addEventListener("wheel", (e) => { if (e.ctrlKey) { e.preventDefault(); if (now.view === "icons") size(keep.size + (e.deltaY < 0 ? 8 : -8)); } }, { passive: false, capture: true });
// A name being written is finished first, as with every press beside it.
sideKeys((d) => { if (!(now.at + d in now.history)) return; if (writes(now)) document.activeElement.blur(); back(d); });
for (const [ev, away] of [["blur", true], ["focus", false]]) addEventListener(ev, (e) => { if (e.target !== window) return; if (away) return; places();
  // Folders open beside the shown one: something may have changed in them meanwhile.
  if (now?.asks.size) reload();
});

// ---------- files dragged over the window ----------
let hot = null, spring = 0, inContent = false, dragged = [], hung = null, rest = null, aims = [], sprung = 0;
const cool = () => { clearTimeout(spring); hot?.classList.remove("drop"); if (hot) { hot = null; aimed(); } };
const tell = (d) => now.host.dispatchEvent(new CustomEvent("finder-drop", { detail: d }));
/** The views forget what hangs over them: the folder under it changes. */
function undrag() { if (now && inContent) tell({ kind: "leave", paths: [] }); inContent = false; }
function heat(b, still = false) {
  if (b === hot) return; cool(); hot = b; aimed(); if (!b) return;
  if (b.dataset.drop !== "mac_into_pc:trash" && closed(b.dataset.drop) && !tagOf(b.dataset.drop) && !b.tab) return; b.classList.add("drop"); if (still) return;
  spring = setTimeout(() => { if (b !== hot) return; const { tab } = b; springs(); if (tab) { if (tab !== now) pick(tab); } else if (!same(b.dataset.drop, now.path)) go(b.dataset.drop); }, 700);
}
/** A folder that waited under the files has opened, and the mouse rests: nothing more is told of it. What is there now takes them. */
function rehang() { if (hung) { rest = hung; hang({ ...hung, still: true }); } }
/** Where files would go that are let go now: to the place with the ring, or nowhere. */
const target = () => (inContent ? now.views.aimed() : hot?.dataset.drop) ?? null;
// An archiver unpacks only when the files are let go, and that takes its time (`late`, in ms). Meanwhile folders open, rows scroll and new ones come;
// the files go where the ring was. The first of `aims` is what the mouse aimed at last, the others came without it.
function aimed() { const to = target(); if (aims.length && aims.at(-1).to !== to) aims.push({ to, when: performance.now() }); }
/** A folder opens now because files rest on it. */
function springs() { sprung = performance.now(); }
on("finder-drop", (d) => {
  if (!d) return; const moved = !hung || d.x !== hung.x || d.y !== hung.y;
  if (d.kind === "drop") {
    if (moved && aims.length < 2) hang({ ...d, kind: "over" });   // a last step of the mouse, and all is still as it was
    let up = performance.now() - (d.late ?? 0); if (sprung && sprung <= up && up - sprung < 150) up = sprung - 1;   // nobody has seen yet what opened there
    const to = moved && aims.length < 2 ? target() : aims.findLast((a) => a.when <= up)?.to ?? null, loads = to === null && inContent && now.waiting;
    hang({ ...d, kind: "leave", paths: [] }); hung = rest = null; aims = []; sprung = 0;
    loads ? say("This folder is still loading. Nothing was moved.") : drop(d.paths, to, d.force ?? ""); return;
  }
  // Told again without a step of the mouse, because the folder that opened is on another disk: it still rests.
  if (rest && (d.kind !== "over" || moved)) rest = null;
  hang(rest ? { ...d, still: true } : d);
  if (d.kind !== "over") { hung = null; aims = []; sprung = 0; return; }
  hung = { ...d, paths: dragged }; if (moved) { aims = [{ to: target(), when: -Infinity }]; sprung = 0; }
});
// The program that gave the files may have ended without a word: then a click takes the ring away. What was aimed at stays known, the files may still come.
addEventListener("pointerdown", () => { if (!hung) return; hang({ ...hung, kind: "leave", paths: [] }); hung = rest = null; }, true);
function hang(d) {
  if (d.paths?.length) dragged = d.paths; else d = { ...d, paths: dragged };
  const over = d.kind === "leave" ? null : document.elementFromPoint(d.x, d.y), inside = !!over && content.contains(over), b = inside ? null : over?.closest?.("[data-drop]") ?? null;
  if (inContent && !inside) tell({ ...d, kind: "leave" }); inContent = inside;
  if (inside && !now.waiting) tell(d);
  heat(b, d.still);
  if (d.kind === "leave") dragged = [];
}

// ---------- start ----------
let placesTurn = 0, placesNow = null;
async function places() { const my = ++placesTurn; try { const p = await call("folder_places"); if (my === placesTurn) { learn(placesNow = p); showPlaces(); } } catch (e) { console.warn("places", e); } }
function showPlaces() { if (placesNow) side.show(placesNow, tagNames); if (now) side.here(now.place ?? now.path); }
on("tags-changed", setTags);
const readTags = () => call("tags_get").then(setTags).catch((e) => console.warn("tags", e));
on("folder-changed", (d) => { for (const t of tabs) if (t.folder && d?.path && (same(t.folder.path, d.path) || t.asks.has(norm(d.path)))) t === now ? reload(t) : t.stale = true; });
on("settings-changed", async (s) => { const was = settings; settings = { ...s }; if (!!was.finder_hidden !== !!s.finder_hidden) for (const t of tabs) reload(t); if (await findPack()) { pack++; foot.again(); badge(); again(); facts(); } });
side.width(keep.width); showSide(keep.side);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
// The first folder does not wait long for colours or the icon pack.
const dressed = keepDressing().then((d) => { settings = { ...d.settings() }; });
const [first] = await Promise.all([call("finder_start").catch(() => null), Promise.race([dressed, wait(600)]), places(), Promise.race([findPack(), wait(400)]), Promise.race([readTags(), wait(300)])]);
addTab(first?.path || "mac_into_pc:recents", { select: first?.select });
for (const end = Date.now() + 300; now.waiting && Date.now() < end;) await wait(8);   // a slow folder shows its window first
drawn();
if (!live) window.__finder = { tabs, get now() { return now; }, DO, go };   // for the scripts that test the page

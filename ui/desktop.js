// The desktop: the files of the user's and the shared desktop as icons on the wallpaper. Where they stand is worked out in
// desktop/places.js; rules for names and choosing, menus and folder pictures are those of the Finder. The widgets over them: desktop/widgets.js.
import { live, call, on, keepDressing, iconUrl, packUrl, sharp, thumbUrl, wallpaperUrl, wallUrl } from "./bridge.js";
import { paint } from "./icons.js";
import { el, openMenu, closeMenu, menuOpen } from "./finder/menu.js";
import { findPack, folderIcon, learn } from "./finder/folders.js";
import { cutMiddle, nameLines, lassoed, typed, mayDrop, parentOf, same } from "./finder/select.js";
import { arrange, cleanUp, grid, hasRoom, inOrder, key, lastSpot, move, reach, sameGrid, sameRows, rectOf, shownName, SORTS, spotAt, stemLength, step, toSave, touched, wholeName } from "./desktop/places.js";
import { binPicture } from "./desktop/bin.js";
import { faint, fileDo, fileDrag, fileOut } from "./desktop/files.js";
import { show as picture } from "./desktop/pictures.js";
import { look as shadeOf, words } from "./desktop/shade.js";
import { createWidgets } from "./desktop/widgets.js";

const sample = live ? null : await import("./desktop/sample.js");
const $ = (id) => document.getElementById(id), root = document.documentElement, ground = $("icons");
paint();

// ---------- what is there ----------
let st = { folders: [], system: [], hidden: false, sort: "none", icon: 64, top: 34, bottom: 82 }, settings = {};
const spots = new Map();     // key of the path -> { path, col, row }: where each stands, also those that this screen has no room for
const lists = new Map();     // folder -> its entries
const cells = new Map();     // path -> { el, pic, img, name, e, said }
let onDesk = new Map();      // key of the path -> the path of what is on the desktop now
let items = [], g = null, place = new Map(), wish = null, chose = 0;
let sel = new Set(), lead = null, anchor = null;
const entry = (p) => cells.get(p)?.e, chosen = () => inOrder(place).filter((p) => sel.has(p)).map(entry), paths = (l = chosen()) => l.map((e) => e.path);
const home = () => st.folders[0];
// What Windows itself puts there: This PC, the person's own folder, Network, the Trash. It opens and moves about, and nothing else.
const TRASH = "mac_into_pc:trash", KEPT = "This belongs to Windows and stays here.", real = (e) => !e.system || e.system === "home", files = (l = chosen()) => l.filter((e) => !e.system);
const own = ({ kind, path, name }) => ({ path, name, system: kind, kind: "folder", type_name: kind === "home" ? "Folder" : name, is_dir: true, size: null, modified: 0, created: 0, hidden: false, online_only: false });
const boxes = () => learn({ favourites: [], cloud: [], drives: [{ path: "mac_into_pc:network", sign: "network" }] });
let full = false;
/** Windows does not say when the Trash fills: it is asked when something else happens here. */
async function askBin() { if (!st.system.some((s) => s.kind === "trash")) return; try { full = (await call("bin_state")).items > 0; } catch { return; } const c = cells.get(TRASH); if (c) pictureOf(c); }

// ---------- words ----------
let sayEnd = 0;
function say(text) { const p = $("say"); clearTimeout(sayEnd); p.hidden = false; p.textContent = text; sayEnd = setTimeout(() => { p.hidden = true; p.textContent = ""; }, 6000); }
/** An empty error: the person said no in a question of Windows, and knows it. */
const fail = (e) => { if (e !== "") say(typeof e === "string" && e ? e : "That did not work. Try again."); };

// ---------- saving ----------
let saving = 0;
function save() { clearTimeout(saving); saving = setTimeout(() => call("desktop_save", { spots: toSave(spots, items), sort: st.sort, icon: st.icon }).catch(fail), 250); }
const stand = (map) => { for (const [path, s] of map) { spots.delete(key(path)); spots.set(key(path), { path, col: s.col, row: s.row }); } };

// ---------- the widgets ----------
const screen = () => ({ w: innerWidth, h: innerHeight, top: st.top, bottom: st.bottom });
const cards = createWidgets({
  layer: $("widgets"), wall: $("wall"), icons: [ground, $("more")], screen, settings: () => settings, say, fail, changed: () => { if (g) draw({ glide: true }); }, paper: (v) => sample?.sharp ?? wallUrl(v),
  begun: () => { edit?.end(true); clearTimeout(slow); letGo(); choose([]); options(false); },
  ended: () => { if ([document.body, $("widgets"), null].includes(document.activeElement)) back(); },
});

// ---------- drawing ----------
const pen = document.createElement("canvas").getContext("2d"), wide = new Map();
const measure = (s) => { let w = wide.get(s); if (w === undefined) { if (wide.size > 9000) wide.clear(); pen.font = `450 12px ${getComputedStyle(root).getPropertyValue("--font")}`; pen.letterSpacing = ".24px"; wide.set(s, w = pen.measureText(s).width); } return w; };
/** A place begins on a whole pixel of the screen, or every icon and name in it gets soft. */
const there = (r) => { const k = devicePixelRatio || 1; return `translate(${Math.round(r.x * k) / k}px,${Math.round(r.y * k) / k}px)`; };
const iconOf = (e, size) => e.system === "computer" ? folderIcon({ path: "mac_into_pc:computer" }, size) : e.is_dir ? folderIcon(e, size) : live ? iconUrl(e.path, sharp(size)) : sample.sampleIcon(e);
const thumbOf = (e, size) => live ? `${thumbUrl(e.path, sharp(size))}&v=${e.modified}` : sample.samplePicture(e) ?? sample.sampleIcon(e);
const showsItself = (e) => !e.system && ["image", "video", "pdf"].includes(e.kind) && !e.online_only;
let ids = 0;
function make(e) {
  const c = { el: el("div", "d-cell"), pic: el("div", "d-pic hot"), img: new Image(), box: el("div", "d-name"), name: el("span", "hot"), e };
  c.img.alt = ""; c.img.draggable = false; c.name.dir = "auto"; c.el.id = "d" + ++ids; c.el.setAttribute("role", "option"); c.el.path = e.path;
  c.pic.append(c.img); c.box.append(c.name); c.el.append(c.pic, c.box); ground.append(c.el); return c;
}
function write(c) {
  const name = renaming.get(c.e.path) ?? shownName(c.e), tags = tagsOf(c.e.path), said = [g.cell, g.lines, name, ...tags].join("/"); c.el.setAttribute("aria-label", [name, c.e.type_name, ...tags].join(", "));
  if (c.said === said) return; c.said = said;
  const plain = name.replace(/\s+/g, " "), dots = tags.slice(-3), room = g.cell - 10 - (dots.length && 9 + 6 * dots.length), l = g.lines > 1 ? nameLines(plain, room, measure) : [cutMiddle(plain, room, measure)];
  c.name.replaceChildren(...dots.map((t) => { const i = el("i", "d-tag"); i.dataset.tag = t.toLowerCase(); return i; }), l[0], ...(l[1] ? [document.createElement("br"), l[1]] : []));
  l.at(-1).includes("\u2026") ? c.name.title = name : c.name.removeAttribute("title");
}
const pictureOf = (c) => picture(c.img, c.e.system === "trash" ? [...(live ? [packUrl(full ? "Trash Full" : "Trash Empty", sharp(g.icon))] : []), binPicture(full)] : showsItself(c.e) ? [thumbOf(c.e, g.icon), iconOf(c.e, g.icon)] : [iconOf(c.e, g.icon)], { photo: showsItself(c.e), page: c.e.kind === "pdf" });
/** Puts everything where it belongs. Ends when the pictures stand. */
function draw({ glide = false } = {}) {
  cards.lay(glide); const list = st.icons === false ? [] : items;   // Windows shows no icons: only the widgets
  if (place.size) stood = { g, at: place }; g = grid({ ...screen(), icon: st.icon, rects: cards.rects }, list.length);
  // While the grid is the same only those move that were moved. At the start the last time counts, once the widgets and the bars are there too.
  const now = sameGrid(stood?.g, g) ? stood.at : null, a = arrange(list, spots, g, { sort: st.sort, must, stay: sameGrid(before?.g, g) ? asBefore(now ?? new Map()) : now, keep: sameRows(stood?.g, g) ? stood.at : null }); place = a.place;
  for (const l of landings) { const mine = a.fresh.filter((p) => l.takes(p)); if (mine.length) for (const [p, s] of move(place, mine, g, () => l.at)) { place.set(p, s); l.put.add(key(p)); } }
  if (a.fresh.length) { stand(new Map(a.fresh.map((p) => [p, place.get(p)]))); save(); }
  root.style.setProperty("--cell", g.cell + "px"); root.style.setProperty("--high", g.high + "px"); root.style.setProperty("--icon", g.icon + "px"); root.style.setProperty("--top", st.top + "px"); root.style.setProperty("--bottom", st.bottom + "px");
  ground.classList.toggle("glide", glide);
  const here = new Map(list.filter((e) => place.has(e.path)).map((e) => [e.path, e])), tile = $("more"); tile.hidden = !a.more.length;
  if (a.more.length) { const spot = lastSpot(g), r = rectOf(g, spot); tile.classList.toggle("over", !!g.blocked?.has(spot.col * g.rows + spot.row)); tile.style.transform = there(r); tile.querySelector(".d-name span").textContent = `${a.more.length} more`; tile.title = "Show all in the Finder"; }
  for (const [p, c] of cells) if (!here.has(p)) { if (edit?.path === p) edit.end(false); c.el.remove(); cells.delete(p); }
  for (const p of [...sel]) if (!here.has(p)) sel.delete(p);
  if (!here.has(lead)) lead = null; if (!here.has(anchor)) anchor = null;
  const all = [];
  for (const [p, e] of here) { let c = cells.get(p); if (!c) cells.set(p, c = make(e)); c.e = e; c.el.classList.toggle("faint", e.hidden); write(c); all.push(pictureOf(c)); }
  // For a screen reader and for the eye: the same order.
  inOrder(place).forEach((p, i) => { const c = cells.get(p), s = place.get(p), r = rectOf(g, s); c.el.style.transform = there(r); c.el.setAttribute("aria-posinset", i + 1); c.el.setAttribute("aria-setsize", place.size); });
  if (list.length && (!before || st.folders.every((f) => lists.has(f)))) shows(); shades(); edit?.put(); mark(); return Promise.allSettled(all);
}
// Where the icons show, and in which grid. One may stand away from its own place, which it gets back when the widget over it goes or the screen is the
// old one again. That is not to happen because Mac_into_pc was closed. Only for this screen, so it is not among the saved places.
let said = null, stood = null, before = null;   // stood: when icons were shown last. before: when Mac_into_pc was closed, only for its start
try { const k = JSON.parse(localStorage.getItem("desktop-shows")); before = { g: { ...k.g, blocked: k.g.blocked && new Set(k.g.blocked) }, at: k.at.filter(([p, s]) => typeof p === "string" && Number.isInteger(s.col) && Number.isInteger(s.row)) }; } catch { /* the first time */ }
/** Each where it showed then, if its own place is still the same and nobody stands there or has got that place since. `now`: these stand already. */
function asBefore(now) {
  const same = before.at.filter(([p, , own]) => own === ownOf(p)), old = new Set(same.map(([p]) => p)), spot = (s) => `${s.col},${s.row}`;
  const taken = new Set([...[...now.values()].map(spot), ...items.filter((e) => !old.has(e.path)).map((e) => ownOf(e.path))]);
  return new Map([...same.filter(([p, s]) => !now.has(p) && !taken.has(spot(s))), ...now]);
}
const ownOf = (p) => { const s = spots.get(key(p)); return s ? `${s.col},${s.row}` : null; };
function shows() { const now = JSON.stringify({ g: { ...g, blocked: g.blocked && [...g.blocked] }, at: [...place].map(([p, s]) => [p, s, ownOf(p)]) }); if (now !== said) try { localStorage.setItem("desktop-shows", said = now); } catch {} }
function shades() {
  if (!g) return;
  const at = (r, lines) => [r.x + 5, r.y + g.icon + 10, r.w - 10, lines > 1 ? 32 : 16], names = [...cells].map(([p, c]) => [c.el, at(rectOf(g, place.get(p)), g.lines)]);
  if (g.more) names.push([$("more"), at(rectOf(g, lastSpot(g)), 1)]);
  const { halo } = words(names.map(([, r]) => r)); cards.shade();
  names.forEach(([el], i) => el.style.setProperty("--halo", halo[i]));
}
function mark() {
  for (const [p, c] of cells) { const on = sel.has(p), l = c.el.classList; l.toggle("sel", on); l.toggle("lead", p === lead); l.toggle("drop", over === p); l.toggle("dim", cut.has(p)); l.toggle("edit", edit?.path === p); c.el.setAttribute("aria-selected", on); }
  const c = lead && cells.get(lead); c ? ground.setAttribute("aria-activedescendant", c.el.id) : ground.removeAttribute("aria-activedescendant");
}
function choose(set, l = [...set].at(-1) ?? null, { hand = true } = {}) {
  if (hand) chose++;
  sel = new Set(set); lead = l; if (!sel.size || sel.size === 1) anchor = l; mark();
}

// ---------- reading the folders ----------
let reading = false, again = false, first = true, pictures = Promise.resolve();
const must = new Set();   // made or moved here: they show also when the room is short, the last one first
const want = (l) => { for (const p of l) { must.delete(p); must.add(p); } };
async function listOf(path) {
  const l = (await call("folder_list", { path, hidden: st.hidden })).items.filter((e) => !/\\desktop\.ini$/i.test(e.path)), h = l.filter((e) => e.hidden); if (!h.length) return l;
  const may = new Set(await faint(h.map((e) => e.path)).catch(() => [])); return l.filter((e) => !e.hidden || may.has(e.path));
}
/** What changes while it reads makes it read once more. While a name is written, or on its way, the icons stay. */
async function reload() {
  if (reading || edit || renaming.size) { again = true; return; }
  reading = true; again = false; const landed = [...landings].filter((l) => l.done);
  const got = await Promise.allSettled(st.folders.map(listOf)), bad = [];
  st.folders.forEach((f, i) => got[i].status === "fulfilled" ? lists.set(f, got[i].value) : bad.push(got[i].reason));
  reading = false;
  if (bad.length && first) fail(bad[0]); // one of the two cannot be read: the other still shows
  first = false; const all = [...st.system.map(own), ...st.folders.flatMap((f) => lists.get(f) ?? [])];
  if (twins.size) { const is = new Set(all.map((e) => key(e.path))), come = all.filter((e) => !onDesk.has(key(e.path))); for (const p of [...onDesk.values()]) if (!is.has(key(p))) { const e = come.find((e) => twins.has(`${key(p)}\n${key(e.path)}`)); if (e) renamed(p, e.path); } }
  items = all;
  if (landings.size) for (const e of items) if (!onDesk.has(key(e.path)) && [...landings].some((l) => l.named(e.path))) spots.delete(key(e.path));   // it comes where it was let go, not where one of that name stood before
  onDesk = new Map(items.map((e) => [key(e.path), e.path]));
  pictures = draw({ glide: !!place.size }); for (const l of landed) landings.delete(l); grant(); askBin();
  if (again) reload();
}
/** The result of a command is chosen once it is there, unless the person has done something else since. */
function grant() {
  const w = wish; if (!w) return; if (w.chose !== chose) { wish = null; return; }
  const is = w.paths.map((p) => items.find((e) => same(e.path, p))?.path).filter(Boolean); if (!is.length) return;
  wish = null; choose(is, is[0], { hand: false }); if (w.rename) startRename(is[0]);
}

// ---------- work with files ----------
const busy = new Set(), renaming = new Map(), cut = new Set();
const HOLDS = new Set(["trash", "rename", "drop", "open"]), MAKES = new Set(["new-folder", "duplicate", "compress", "shortcut", "clip-paste", "undo"]);
// Where new files go that were let go at a place. The answer may be minutes away, when the person is asked or much is copied: until then only files of these
// names go there, and not whatever else turns up. Each stays until the folder was read after its command has ended.
const landings = new Set();
function landing(list, at) {
  const last = (p) => p.split("\\").pop().toLowerCase(), names = (list.length ? list : ["new folder"]).map((p) => { const n = last(p), d = n.lastIndexOf("."); return [n, d > 0 ? n.slice(0, d) : n, d > 0 ? n.slice(d) : ""]; });
  const all = list.some((p) => /\\\$recycle\.bin\\/i.test(p));   // the names in there are those of Windows
  return { at, done: false, made: [], put: new Set(), named: (p) => st.folders.some((f) => same(parentOf(p), f)) && names.some(([whole]) => last(p) === whole), takes(p) { const n = last(p); return this.made.some((m) => same(m, p)) || st.folders.some((f) => same(parentOf(p), f)) && (all || names.some(([whole, a, b]) => n.startsWith(whole) || n.startsWith(a) && n.endsWith(b))); } };
}
const twins = new Set();   // names that one file had: Undo gives it another one of them
/** Has a new name: the icon, its place and what the person holds go on with it, before the folder is read again. */
function renamed(old, now) {
  const has = spots.get(key(old)), at = place.get(old);
  // Its place may be one that another took over since; then the one where it shows counts.
  const spot = has && !(st.sort === "none" && at && [...place].some(([p, s]) => p !== old && s.col === has.col && s.row === has.row)) ? has : st.sort === "none" ? at : has;
  spots.delete(key(old)); if (spot) { stand([[now, spot]]); save(); } twins.add(`${key(old)}\n${key(now)}`).add(`${key(now)}\n${key(old)}`);
  const e = items.find((x) => x.path === old); if (!e || old === now) return;
  const to = (p) => p === old ? now : p, n = { ...e, path: now, name: now.split("\\").pop() }, swap = (l) => l.map((x) => x === e ? n : x);
  items = swap(items); for (const [f, l] of lists) lists.set(f, swap(l)); onDesk.delete(key(old)); onDesk.set(key(now), now);
  place = new Map([...place].map(([p, s]) => [to(p), s])); sel = new Set([...sel].map(to)); lead = to(lead); anchor = to(anchor); over = to(over);
  const c = cells.get(old); if (c) { cells.delete(old); cells.set(now, c); c.e = n; c.el.path = now; }
  dragged = dragged.map(to); if (from) from.path = to(from.path); if (press) press.p = to(press.p); if (carry) carry.files = carry.files.map(to); if (last) last.p = to(last.p);
}
/** One command. What came back is chosen. Null when it did not work, then the sentence was shown, or when the person said stop. */
async function work(what, list, { to = null, name = null, at = null, rename = false } = {}) {
  if (list.some((p) => busy.has(p))) { if (what !== "open") say("This item is still being changed. Try again in a moment."); if (what === "rename" && renaming.delete(list[0]) && cells.has(list[0])) write(cells.get(list[0])); return null; }
  const held = HOLDS.has(what) ? list : []; for (const p of held) busy.add(p);
  const mine = chose, changes = !["open", "clip-copy", "clip-cut", "properties"].includes(what), land = at && landing(list, at); if (land) landings.add(land);
  try {
    const made = await fileDo(what === "rename" ? "rename-whole" : what, list, { to, name });   // the name was seen with its ending
    // The place of a file goes with its new name, before anybody reads the folder.
    if (what === "rename") { renaming.delete(list[0]); if (made[0]) renamed(list[0], made[0]); }
    if ((MAKES.has(what) || what === "rename" || (what === "drop" && same(to, home()))) && made.length) { want(made); wish = { paths: made, rename, chose: mine }; }
    if (what === "clip-cut") { cut.clear(); for (const p of list) cut.add(p); mark(); } else if (what === "clip-copy" || what === "clip-paste") cut.clear();
    if (land) { land.done = true; land.made = made; for (const p of made) if (!land.put.has(key(p))) spots.delete(key(p)); } if (changes) await reload();   // those that came meanwhile stand already, or the person has moved them
    return made;
  } catch (e) {   // a part may have been done before it was stopped
    if (land) land.done = true; fail(e); if (renaming.delete(list[0]) && cells.has(list[0])) write(cells.get(list[0])); if (again || changes) reload(); return null;
  } finally { for (const p of held) busy.delete(p); }
}
const preview = (e = entry(lead) ?? chosen()[0]) => { if (e && real(e)) call("quicklook", { path: e.path }).catch(fail); };
function open(list = chosen()) {
  for (const e of list.filter((x) => x.is_dir)) (e.system === "network" ? call("launch", { target: "shell:NetworkPlacesFolder", args: null }) : call("finder_open", { path: e.path })).catch(fail);
  const rest = list.filter((x) => !x.is_dir); if (rest.length) work("open", paths(rest));
}
const newFolder = () => { const k = key(home() + "\\New folder"); if (!onDesk.has(k)) spots.delete(k); return work("new-folder", [], { to: home(), rename: true }); };   // at the next free place, not where the last one of that name stood
/** What is chosen goes into a new folder, whose name is asked for at once. */
async function gather(list) {
  const p = paths(list), made = await work("new-folder", [], { to: home(), at: place.get(p[0]) }); if (!made?.[0]) return;
  const mine = chose; await work("drop", p, { to: made[0], name: "move" }); if (mine === chose && cells.has(made[0])) startRename(made[0]);
}
/** Get Info is a small window of its own. */
const about = (list) => call("small_open", { what: "info", arg: { paths: list.length ? paths(list) : [home()] } }).catch(fail);

// ---------- tags ----------
let tagNames = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"], tagged = new Map(), tagging = Promise.resolve();
function tagsOf(path) { return tagged.get(key(path)) ?? []; }
function setTags(t) { if (!t) return; if (t.colors?.length) tagNames = t.colors; tagged = new Map(Object.entries(t.of ?? {}).map(([p, names]) => [key(p), names])); if (g) for (const c of cells.values()) write(c); }
/** Gives or takes one tag and leaves the others. One wish after the other: each builds on what the last one left. */
const giveTag = (list, name, on) => tagging = tagging.then(async () => {
  for (const p of list) { const had = tagsOf(p); if (had.includes(name) !== on) setTags(await call("tags_set", { paths: [p], tags: on ? [...had, name] : had.filter((t) => t !== name) })); }
}).catch(fail);
const tagRows = (p) => tagNames.map((name) => { const on = p.every((x) => tagsOf(x).includes(name)); return { label: name, name, dot: name, on, run: () => giveTag(p, name, !on) }; });
function sortBy(by) { before = null; if (st.sort === "none") stand(place); st.sort = by; if (by === "none") stand(place); draw({ glide: true }); save(); labels(); }
function tidy() { before = null; if (st.sort === "none") { place = cleanUp(place, g); stand(place); save(); } draw({ glide: true }); }

// ---------- renaming ----------
let edit = null;
function startRename(path = lead) {
  const c = cells.get(path); if (!c || edit?.path === path) return;
  if (c.e.system) return say(KEPT);
  if (busy.has(path)) return say("This item is still being changed. Try again in a moment.");
  chose++; edit?.end(true); clearTimeout(slow); if (sel.size !== 1 || !sel.has(path)) choose([path], path, { hand: false });
  const f = el("textarea", "d-edit"), before = shownName(c.e); f.value = before; f.rows = 1; f.spellcheck = false; f.setAttribute("aria-label", "New name");
  const mine = edit = {
    path,
    put() {
      const r = rectOf(g, place.get(path)), w = Math.min(g.cell + 14, Math.max(44, Math.ceil(measure(f.value)) + 14)); f.style.width = w + "px"; f.style.height = "0"; f.style.height = Math.min(82, Math.max(18, f.scrollHeight)) + "px";
      f.style.transform = `translate(${Math.round(Math.min(innerWidth - w - 5, r.x + (r.w - w) / 2))}px,${r.y + g.icon + 9}px)`;
    },
    async end(keep, focus) {
      if (edit !== mine) return; edit = null; const name = f.value.replace(/[\r\n]+/g, " ").trim(); f.remove(); mark(); if (focus) ground.focus({ preventScroll: true });
      const whole = wholeName(c.e, name);
      if (keep && name && name !== before && whole !== wholeName(c.e, before)) { renaming.set(path, shownName({ ...c.e, path: whole, name: whole })); write(c); await work("rename", [path], { name: whole }); }   // shown at once
      if (again) reload();
    },
  };
  ground.append(f); mine.put(); mark(); f.focus({ preventScroll: true }); f.setSelectionRange(0, stemLength(c.e));
  f.addEventListener("input", () => mine.put());
  // Another window in front is not leaving the field: the text waits.
  f.addEventListener("blur", () => { if (document.hasFocus() || document.activeElement !== f) mine.end(true); });
  f.addEventListener("keydown", (k) => { k.stopPropagation(); if (k.isComposing) return; if (k.key === "Enter" || k.key === "Tab") { k.preventDefault(); mine.end(true, true); } else if (k.key === "Escape") { k.preventDefault(); mine.end(false, true); } });
  for (const n of ["pointerdown", "dblclick", "contextmenu"]) f.addEventListener(n, (k) => k.stopPropagation());
}
// ---------- mouse ----------
let over = null, dragged = [];   // the folder under the mouse that would take the files, and the files
let press = null, lasso = null, carry = null, slow = 0, last = null, from = null, awake = 0;
const hit = (t) => t.closest?.(".hot")?.closest(".d-cell")?.path ?? null;
/** A second finger, or a mouse that only passes by while a pen draws, is not the one that holds something. */
const other = (e) => { const q = carry ?? lasso ?? press; return !!q && e.pointerId !== q.id; };
ground.addEventListener("pointerdown", (e) => {
  if (carry || lasso) { if (other(e) && ground.hasPointerCapture((carry ?? lasso).id)) return e.preventDefault(); letGo(); }   // let go where this page did not hear it
  root.classList.remove("keys"); clearTimeout(slow); word.s = ""; e.preventDefault(); if (edit) edit.end(true); ground.focus({ preventScroll: true });
  const p = hit(e.target), had = p && sel.has(p), more = e.ctrlKey || e.metaKey || e.shiftKey, was = new Set(sel);
  if (e.button === 2) { if (!p) choose([]); else if (!had) choose([p], p); return; }
  if (e.button) return;
  const twice = p && last?.p === p && e.timeStamp - last.t < 500; last = p ? { p, t: e.timeStamp, twice } : null;
  if (!p) { if (!more) choose([]); }
  else if (more) { const s = new Set(sel); had && !e.shiftKey ? s.delete(p) : s.add(p); choose(s, p); }
  else if (!had) choose([p], p); else { lead = p; chose++; mark(); }
  press = { p, x: e.clientX, y: e.clientY, id: e.pointerId, base: more ? was : new Set(), mods: { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey }, single: had && !more, rename: had && !entry(p).system && was.size === 1 && !more && !twice && !!e.target.closest(".d-name") && Date.now() - awake > 400 };
});
addEventListener("pointermove", (e) => {
  if (other(e)) return;
  if (!(e.buttons & 1) && (press || lasso || carry)) return letGo();   // the same
  if (lasso) return tug(e);
  if (carry) return bring(e);
  if (!press || Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4) return;
  const q = press; press = null;
  if (q.p) { if (!sel.has(q.p) || !place.has(q.p)) return; from = { x: q.x, y: q.y, path: q.p }; const l = paths(files());
    // Within the desktop the page moves them itself: a drag of Windows would come back here only by a long way round.
    const mine = carry = { x: q.x, y: q.y, id: q.id, files: l, cells: [...sel].map((p) => cells.get(p)).filter(Boolean) }; for (const c of carry.cells) c.el.classList.add("carry"); hold(q.id); bring(e);
    // Over another window it goes on as a drag of Windows, which every program understands. The icons of Windows itself stay here.
    if (l.length) fileOut().then(async (how) => {
      if (how !== "out" || carry !== mine) return; const l = mine.files, start = from; putDown(); try { ground.releasePointerCapture(mine.id); } catch { /* the pointer is gone */ }
      // The news of a drop on the desktop itself may come after the answer. And the answer may come when the next one is in the hand.
      try { if (await fileDrag(l) === "move") reload(); } finally { if (from === start) { putDown(); setTimeout(() => { if (from === start) from = null; }, 1000); } }
    }).catch(fail);
    return; }
  lasso = { ...q, box: el("div", "d-lasso"), k: null }; ground.append(lasso.box); hold(q.id); tug(e);
});
const hold = (id) => { try { ground.setPointerCapture(id); } catch { /* the pointer is gone */ } };
const forced = (e) => e.ctrlKey ? "copy" : e.shiftKey ? "move" : "";
function bring(e) {
  for (const c of carry.cells) c.el.style.translate = `${e.clientX - carry.x}px ${e.clientY - carry.y}px`;
  dragged = carry.files; show({ x: e.clientX, y: e.clientY, force: forced(e) });
}
/** What would happen here: the folder that takes them is marked, or the place where the held one will stand. */
function show(d) {
  const to = dragged.length ? aim(d) : null; if (to !== over) { over = to; mark(); }
  if (to || !g || st.sort !== "none") return landAt(null);
  const w = way(d, dragged); if (w) return landAt(w.spot ?? move(place, w.list, g, w.to, true).get(w.held));
  const at = spotAt(g, d.x, d.y), k = "?"; landAt(hasRoom(place, g) ? move(new Map([...place, [k, at]]), [k], g, () => at).get(k) : null);
}
/** How icons of the desktop itself move: { list, held, cols, rows, to }, all as far as the one that was held. Null: files from elsewhere, or copies.
 *  With { spot }: none of them shows, they wait in "N more". */
function way(d, files) {
  const mine = files.map((p) => onDesk.get(key(p))), at = (l, held, cols, rows) => { [cols, rows] = reach(place, l, g, cols, rows); return { list: l, held, cols, rows, to: (s) => ({ col: s.col + cols, row: s.row + rows }) }; };
  if (files.length && (d.force === "copy" || !(carry ? mine.some(Boolean) : mine.every(Boolean)))) return null;
  const a = from && (carry || mine.includes(from.path) || entry(from.path)?.system) ? from : null, l = [...new Set([...mine, ...(a ? paths(chosen().filter((e) => e.system)) : [])])].filter((p) => p && place.has(p));
  if (!l.length) return mine.some(Boolean) ? { list: mine.filter(Boolean), spot: spotAt(g, d.x, d.y) } : null;
  if (a) return at(l, place.has(a.path) ? a.path : l[0], ...across(a, d.x, d.y));
  const s = spotAt(g, d.x, d.y), one = place.get(l[0]); return at(l, l[0], s.col - one.col, s.row - one.row);
}
const land = el("div", "d-land");
function landAt(s) {
  if (!s) return land.remove(); const r = rectOf(g, s); if (!land.isConnected) ground.prepend(land);
  land.style.cssText = `transform:translate(${r.x + 3}px,${r.y - 2}px);width:${r.w - 6}px;height:${r.h - 2}px`;
}
/** Out of the hand, and every mark of it gone. Where it began stays known: it may go on as a drag of Windows. */
const putDown = () => { for (const c of carry?.cells ?? []) { c.el.classList.remove("carry"); c.el.style.translate = ""; } landAt(null); dragged = []; if (over) { over = null; mark(); } const was = carry; carry = null; return was; };
/** Nothing is held any more, and nothing happens. What is outside as a drag of Windows may still come back. */
const letGo = () => { press = null; endLasso(); if (carry) from = null; putDown(); };
/** Icons of the desktop itself only stand somewhere else now. One that stood there changes places. */
function shift(w) {
  if (!w.spot && !w.cols && !w.rows) return;
  if (st.sort !== "none") return say(`The icons are sorted by ${SORTS[st.sort].toLowerCase()}. To place them yourself, right-click the desktop and choose Sort By, None.`);
  before = null;
  if (w.spot) { want(w.list); stand(w.list.map((p) => [p, w.spot])); place = new Map([...place].filter(([, s]) => s.col !== w.spot.col || s.row !== w.spot.row)); }
  else { const to = move(place, w.list, g, w.to, true); want([...to.keys()].reverse()); stand(to); place = new Map([...place, ...to]); }
  draw({ glide: true }); save();
}
const across = (a, x, y) => [-Math.round((x - a.x) / g.cell), Math.round((y - a.y) / g.high)];
function tug(e) {
  const q = lasso, [l, t, r, b] = [Math.min(q.x, e.clientX), Math.min(q.y, e.clientY), Math.max(q.x, e.clientX), Math.max(q.y, e.clientY)];
  q.box.style.cssText = `transform:translate(${l}px,${t}px);width:${r - l}px;height:${b - t}px`;
  const is = touched(place, g, l, t, r, b), k = is.join("\n"); if (k !== q.k) { q.k = k; choose(lassoed(q.base, is, q.mods), is.at(-1) ?? null); }
}
const endLasso = () => { lasso?.box.remove(); lasso = null; };
addEventListener("pointerup", (e) => {
  if (other(e)) return;
  if (lasso) return endLasso();
  if (carry) {
    // Where to is asked while they are still in the hand: at its old place one of them could take the others in.
    bring(e); const d = { x: e.clientX, y: e.clientY, force: forced(e) }, l = carry.files.filter((p) => onDesk.has(key(p))), to = over, w = to ? null : way(d, l), was = putDown();
    // Those in the hand stand at once where they were let go; who changes places with them glides.
    for (const c of was.cells) c.el.classList.add("still"); requestAnimationFrame(() => requestAnimationFrame(() => { for (const c of was.cells) c.el.classList.remove("still"); }));
    from = null; if (l.length || w) fell(d, l, to, w); return;
  }
  const q = press; press = null; if (!q?.p || e.button) return;
  if (q.single && sel.size > 1) choose([q.p], q.p);
  if (q.rename) slow = setTimeout(() => { if (sel.size === 1 && sel.has(q.p) && document.hasFocus()) startRename(q.p); }, 520);
});
addEventListener("pointercancel", (e) => { if (!other(e)) letGo(); });
// After "pointerup", when there was one. A finger is held by the picture first, and its loss is told here too: that is not ours.
ground.addEventListener("lostpointercapture", (e) => { if (e.target === ground && (carry || lasso) && !other(e)) letGo(); });
ground.addEventListener("dragstart", (e) => e.preventDefault());
ground.addEventListener("dblclick", (e) => { clearTimeout(slow); const p = hit(e.target); if (p && last?.p === p && last.twice) open(sel.has(p) ? chosen() : [entry(p)]); });
document.addEventListener("contextmenu", (e) => {
  if (e.target.closest?.("input, textarea, [contenteditable]")) return; e.preventDefault(); if (carry || lasso) return letGo(); if (!ground.contains(e.target)) return; clearTimeout(slow); press = null;   // the right button in the middle of it: as if nothing was
  let x = e.clientX, y = e.clientY; if (e.button !== 2) { const r = (cells.get(lead)?.pic ?? ground).getBoundingClientRect(); x = r.left + Math.min(r.width / 2, 200); y = r.top + Math.min(r.height / 2, 200); }   // the menu key
  sel.size ? itemMenu(chosen(), { x, y }) : groundMenu({ x, y });
});

// ---------- files dragged over the desktop ----------
/** What the pointer is over: a folder that may take these, else the ground. */
const aim = (d) => { const p = hit(document.elementFromPoint(d.x, d.y) ?? ground), e = p && entry(p); if (e?.system === "trash") return dragged.length ? p : null; return e?.is_dir && real(e) && mayDrop(dragged, p, d.force === "copy") ? p : null; };
on("finder-drop", (d) => {
  if (!d || cards.editing || carry) return; if (d.paths?.length) dragged = d.paths;
  if (d.kind === "over") return show(d);
  if (d.kind !== "drop" || !dragged.length || !g) return void putDown();
  const list = dragged, to = aim(d), w = to ? null : way(d, list); putDown(); from = null; fell(d, list, to, w);
});
/** Let go at `d`: into the folder `to`, to another place on the desktop (`w`, see way), or here from elsewhere. */
function fell(d, list, to, w) {
  if (to === TRASH) return void work("trash", list);
  if (to) return void work("drop", list, { to, name: d.force ?? "" });
  if (w) return shift(w);
  const mine = list.map((p) => onDesk.get(key(p))), at = spotAt(g, d.x, d.y);
  if (mine.every(Boolean)) return void work("duplicate", mine, { at });
  work("drop", list, { to: home(), name: d.force ?? "", at });
}

// ---------- menus ----------
const sortRows = () => Object.entries(SORTS).flatMap(([by, label]) => [{ label, on: st.sort === by, run: () => sortBy(by) }, ...(by === "none" ? [null] : [])]);
/** In the order and with the few signs of the Mac. The keys are not told here; they work all the same. */
function itemMenu(all, at) {
  const list = files(all), about_ = all.filter(real), first = { label: "Open", run: () => open(all) }, info = { label: "Get Info", run: () => about(about_) };
  if (!list.length) return openMenu([first, ...(about_.length ? [null, info] : [])], at, all.length === 1 ? all[0].name : `${all.length} items`);
  const one = list.length === 1 ? list[0] : null, p = paths(list), do_ = (what) => () => work(what, p), picture = one && !one.online_only && ["image", "video"].includes(one.kind);
  openMenu([
    ...(one ? [] : [{ label: `New Folder with Selection (${list.length} Items)`, run: () => gather(list) }]), first, ...(one && !one.is_dir ? [{ label: "Open With\u2026", run: do_("open-with") }] : []), null,
    { label: "Move to Trash", sign: "bin", run: do_("trash") }, null,
    info, ...(one ? [{ label: "Rename\u2026", run: () => startRename(one.path) }] : []), { label: "Compress", run: do_("compress") }, { label: "Duplicate", run: do_("duplicate") }, { label: "Make Shortcut", run: do_("shortcut") },
    ...(one ? [{ label: "Quick Look", run: () => preview(one) }] : []), { label: "Copy", run: do_("clip-copy") }, null,
    { tags: tagRows(p) }, { label: "Tags\u2026", sign: "tag", sub: tagRows(p) }, null,
    ...(picture ? [{ label: "Set Desktop Picture", run: () => call("set_settings", { patch: { wallpaper: one.path } }).catch(fail) }] : []), { label: "More from Windows\u2026", run: do_("properties") },
  ], at, one ? shownName(one) : `${list.length} items`);
}
const groundMenu = (at) => openMenu([
  { label: "New Folder", run: newFolder }, null, { label: "Get Info", run: () => about([]) }, { label: "Change Wallpaper\u2026", run: () => call("desktop_menu", { what: "wallpaper" }).catch(fail) }, ...(settings.widgets ? [{ label: "Edit Widgets\u2026", run: cards.ask }] : []), null,
  { label: "Sort By", sub: sortRows() }, { label: "Clean Up", off: !items.length, run: tidy }, { label: "Show View Options", run: () => options(true) },
], at, "Desktop");

// ---------- View Options ----------
const back = () => ground.focus({ preventScroll: true });
const labels = () => { $("said").textContent = `${st.icon} \u00d7 ${st.icon}`; $("size").value = st.icon; $("sort").firstElementChild.textContent = SORTS[st.sort]; };
function options(on) { const o = $("options"), inside = o.contains(document.activeElement); o.hidden = !on; labels(); if (on) $("size").focus({ preventScroll: true }); else if (inside) back(); }
$("options").querySelector(".x").addEventListener("click", () => options(false));
$("options").addEventListener("keydown", (e) => { if (e.key === "Escape") { e.preventDefault(); options(false); } });
$("size").addEventListener("input", () => { before = null; st.icon = +$("size").value; labels(); draw(); save(); });
$("sort").addEventListener("click", () => openMenu(sortRows(), $("sort"), "Sort by"));

// ---------- keys ----------
const word = { s: "", t: 0 };
const KEYS = {
  "Enter": () => { if (sel.size === 1) startRename([...sel][0]); }, " ": () => preview(), "Delete": () => some("trash"), "F5": () => { shade(); reload(); }, "c+o": () => open(), "c+ArrowDown": () => open(), "c+Delete": () => some("trash"), "c+Backspace": () => some("trash"), "c+s+n": newFolder,
  "c+d": () => some("duplicate"), "c+i": () => asked(), "a+Enter": () => asked(), "c+z": () => work("undo", []), "c+c": () => some("clip-copy"), "c+x": () => some("clip-cut"), "c+v": () => work("clip-paste", [], { to: home() }),
  "c+a": () => choose(inOrder(place)), "c+j": () => options($("options").hidden), "c+y": () => preview(),
};
KEYS.F2 = KEYS.Enter;
const some = (what) => { const l = files(); if (l.length) return work(what, paths(l)); if (sel.size) say(KEPT); };
const asked = () => { const l = chosen().filter(real); if (l.length || !sel.size) about(l); };
addEventListener("keydown", (e) => {
  if (e.defaultPrevented || e.isComposing || menuOpen() || cards.editing || !(e.target === document.body || ground.contains(e.target))) return;
  const k = e.key.length === 1 ? e.key.toLowerCase() : e.key, writes = word.s && e.timeStamp - word.t < 900, f = e.getModifierState?.("AltGraph") || (k === " " && writes) ? null : KEYS[(e.ctrlKey ? "c+" : "") + (e.altKey ? "a+" : "") + (e.shiftKey ? "s+" : "") + k];
  if (f) { e.preventDefault(); root.classList.add("keys"); if (!e.repeat) f(); return; }
  if (/^Arrow/.test(k) && !e.altKey && !e.ctrlKey) {
    e.preventDefault(); root.classList.add("keys"); const to = step(place, sel.size ? lead ?? anchor : null, k); if (!to) return;
    return e.shiftKey ? choose(new Set([...sel, to]), to) : choose([to], to);
  }
  if (k === "Home" || k === "End") { e.preventDefault(); const p = inOrder(place).at(k === "Home" ? 0 : -1); if (p) choose([p], p); return; }
  if (k === "Escape") { e.preventDefault(); if (carry) return letGo(); if (lasso) endLasso(); choose([]); return; }
  if (e.key.length === 1 && !e.ctrlKey && !e.altKey) {
    e.preventDefault(); root.classList.add("keys"); word.s = writes ? word.s + e.key : e.key; word.t = e.timeStamp;
    const rows = inOrder(place).map((p) => ({ key: p, entry: { name: shownName(entry(p)) } })), i = typed(rows, word.s); if (i >= 0) choose([rows[i].key], rows[i].key); return;
  }
  if ((e.ctrlKey && /^[a-z]$/i.test(e.key)) || e.key === "F3" || e.key === "F7") e.preventDefault();   // print, find and save of the browser
});
// Chosen icons turn grey while another window has the keyboard.
const greyed = () => root.classList.toggle("away", live ? !document.hasFocus() : new URLSearchParams(location.search).has("away"));
addEventListener("blur", (e) => { if (e.target === window) greyed(); }); addEventListener("focus", (e) => { if (e.target === window) { awake = Date.now(); greyed(); askBin(); } });
$("more").addEventListener("click", (e) => { if (e.detail < 2) call("finder_open", { path: home() }).catch(fail); });   // a double click opens it once

// ---------- wallpaper, settings, screen ----------
let shadeTurn = 0;
async function shade() {
  const url = live ? `${wallpaperUrl()}&v=${++shadeTurn}` : sample.paper ?? wallpaperUrl();
  if (await shadeOf(url)) root.style.setProperty("--paper", `url("${url}")`); shades();
}
let resized = 0, turned = 0;
addEventListener("resize", () => {
  clearTimeout(turned); turned = setTimeout(shade, 250);   // the wallpaper is cut in another way now
  cancelAnimationFrame(resized); resized = requestAnimationFrame(() => { closeMenu(false); cards.putBack(); if (g) draw(); shades(); }); });
on("folder-changed", () => { if (g) reload(); });
on("desktop-changed", (s) => { if (!s || !g) return; const sum = (x) => JSON.stringify([x.folders, x.system, x.hidden]), other = sum(s) !== sum(st); st = { ...st, folders: s.folders, system: s.system, hidden: s.hidden, icons: s.icons, top: s.top, bottom: s.bottom }; other ? reload() : draw({ glide: true }); });
on("tags-changed", setTags); on("look-changed", shade); on("wallpaper-changed", shade);
on("settings-changed", async (s) => { settings = { ...s }; cards.look(); await findPack(); if (g) draw(); });

// ---------- start ----------
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
greyed();
const known = keepDressing().then((d) => { settings = { ...d.settings() }; return cards.look(); });   // ends when the places of the widgets are known
for (let s = 1; ; s = Math.min(30, s * 2)) {
  try { const was = await call("desktop_state"); st = { ...st, ...was }; delete st.spots; for (const x of was.spots) spots.set(key(x.path), x); break; }
  catch (e) { console.warn("desktop", e); await wait(s * 1000); }
}
await Promise.all([shade(), Promise.race([known, wait(900)]), Promise.race([findPack(), wait(400)]), document.fonts.load("500 12px Inter").catch(() => {})]);
boxes();
// The icons of Windows stay until the person's own files stand here, however long that takes.
for (let s = 1; await reload(), !lists.has(home()); s = Math.min(60, s * 2)) { call("desktop_menu", { what: "unread" }).catch(() => {}); await wait(s * 1000); }
await Promise.race([Promise.all([pictures, cards.ready]), wait(1500)]);
call("desktop_menu", { what: "ready" }).catch(() => {});
known.catch(() => {}).then(() => wait(10000)).then(() => { before = null; });   // the bars and the widgets have come
call("tags_get").then(setTags).catch((e) => console.warn("tags", e));
call("folder_places").then((p) => { learn(p); boxes(); draw(); }).catch(() => {});   // folders with a sign of their own, in every language of Windows
if (!live) window.__desk = { cards, get place() { return place; }, get sel() { return [...sel]; }, get grid() { return g; }, startRename, draw, spots };

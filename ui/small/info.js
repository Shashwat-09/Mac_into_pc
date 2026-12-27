// Get Info: everything Windows knows about one file, folder or drive, in sections that open and close and remember it.
// arg: { paths: [...] }, for what lies in the bin { paths, names, binned: true }. Up to MOST of them get a window each, more are added up in one.
import { call, live, on, thumbUrl } from "../bridge.js";
import { bytes, el, icon, lights } from "./copy.js";

export const title = "", width = 302, css = true;
const samples = live ? null : await import("./sample.js");
const MOST = 8, COLORS = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"], KEPT = "mac_into_pc-info-open", nice = new Intl.NumberFormat("en");
const said = (e, or) => typeof e === "string" && e ? e : or;
const button = (cls, text) => { const b = el("button", cls, text); b.type = "button"; return b; };

/** "Today at 9:41 AM", "Saturday, July 14, 2018 at 6:52 PM" */
export function when(s, clock24 = false, now = new Date()) {
  if (!s) return "--";
  const d = new Date(s * 1000), day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime(), n = Math.round((day(now) - day(d)) / 864e5);
  const time = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", hourCycle: clock24 ? "h23" : "h12" }).replace(/\s(?=[AP]M$)/, "\u202f");
  return `${n === 0 ? "Today" : n === 1 ? "Yesterday" : d.toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric", year: "numeric" })} at ${time}`;
}
/** The name without its ending: that part is chosen first. */
export const stemLength = (name) => { const i = name.lastIndexOf("."); return i > 0 ? i : name.length; };
const endingOf = (name) => name.slice(stemLength(name)).toLowerCase();

// ---------- sections ----------
const USUAL = { general: true, more: true, preview: true };
let open;
try { open = { ...USUAL, ...JSON.parse(localStorage.getItem(KEPT)) }; } catch { open = { ...USUAL }; }
const keep = () => { try { localStorage.setItem(KEPT, JSON.stringify(open)); } catch { /* this window only */ } };
const folds = {}, redraw = {};
function fold(id, name, inside, opened = () => {}) {
  const s = el("section"), h = el("h2"), b = button("fold"), body = el("div", "in");
  s.className = "part-" + id; b.append(el("i", "arrow"), el("span", "", name + ":")); h.append(b); b.setAttribute("aria-controls", body.id = "in-" + id); body.append(...inside);
  const put = (on) => { b.setAttribute("aria-expanded", String(on)); body.hidden = !on; if (on) opened(); };
  folds[id] = (on) => { open[id] = on; put(on); };
  b.addEventListener("click", () => { folds[id](body.hidden); keep(); });
  s.append(h, body); put(!!open[id]);
  return s;
}
function table(rows) {
  const dl = el("dl");
  for (const [name, value, id] of rows) { if (value == null || value === "") continue; const dt = el("dt", "", name + ":"), dd = el("dd"); value instanceof Node ? dd.append(value) : dd.textContent = value; if (id) dd.id = id; dl.append(dt, dd); }
  return dl;
}

// ---------- the height: as much as there is, and a bar to scroll only where the screen ends ----------
let page, frame, settle;
function fit() {
  const root = document.documentElement, high = Math.ceil(document.querySelector(".shead").offsetHeight + page.firstElementChild.offsetHeight);
  root.classList.toggle("tall", live && high > screen.availHeight - 8);
  if (!live) return;
  call("small_size", { w: width, h: high }).catch(() => {});
  clearTimeout(settle);
  settle = setTimeout(() => root.classList.toggle("tall", high > innerHeight + 1), 250);   // the screen had no room for all of it
}

// ---------- one item ----------
let at, clock24 = false, more = null, marks = null, busy = false, titled = () => {};
const oops = el("p", "oops"); oops.setAttribute("role", "alert"); oops.hidden = true;
const fail = (e, or) => { oops.textContent = said(e, or); oops.hidden = false; };
const good = () => { oops.hidden = true; };

/** In the bin Windows gives everything a name of its own; the real one comes from the Finder. Tags, name and comments show again when it is back. */
const inBin = (path) => /\\\$recycle\.bin\\/i.test(path);
let outside = [];
const dress = () => { for (const part of outside) part.hidden = at.binned; };
/** Its picture. A folder with a tag has the colour of its first one, as in the Finder. */
function face(size) { const i = icon(at.path, size, at.is_dir); i.classList.add("face"); return i; }
const tint = () => { const t = at.is_dir && !at.is_drive ? at.tags[0] : null; if (t) document.body.dataset.tint = t.toLowerCase(); else delete document.body.dataset.tint; };
function named() {
  titled(`${at.name} Info`);
  const h = document.getElementById("title"); h.title = h.textContent; h.prepend(face(16));
}
function head() {
  const top = el("div", "top"), size = el("span", "size"), name = el("b", "name", at.name), date = el("span", "date", `Modified: ${when(at.modified, clock24)}`);
  size.id = "size"; size.textContent = at.size == null ? "--" : bytes(at.size); name.title = at.name;
  top.append(face(32), name, size, date);
  return top;
}
/** The tags of this path in the newest list. */
const kept = () => { const k = at.path.toLowerCase(); return Object.entries(marks?.of ?? {}).find(([p]) => p.toLowerCase() === k)?.[1]; };
/** It was renamed or moved, here or anywhere else in Mac_into_pc: this window stays with it. */
async function follow(path) {
  if (path === at.path) return;
  at.path = path; at.binned = inBin(path); if (!at.binned) at.name = path.split("\\").pop();
  at.tags = kept() ?? at.tags;
  const draw = () => { dress(); named(); document.querySelector(".top").replaceWith(head()); redraw.tags(); redraw.general(); redraw.name(); };
  draw();
  try {
    const now = await call("info", { path });
    if (path !== at.path) return;                             // it is somewhere else already
    const { name, tags: _, ...rest } = now; Object.assign(at, rest, at.binned ? {} : { name }, at.counted ?? {}); draw();
  } catch { /* what is known stays */ }
  again();
}
/** `steps`: [from, to], to is null for one that is gone. A folder takes along what is in it. */
function went(steps) {
  let path = at.path;
  for (const [was, now] of steps ?? []) {
    const p = path.toLowerCase(), w = was.toLowerCase();
    if (p !== w && !p.startsWith(w + "\\")) continue;
    if (now == null) return fail("This item is not there any more.");
    path = now + path.slice(was.length);
  }
  return follow(path);
}

function tags() {
  const box = el("div", "tags"), field = button("tagfield"), dots = el("div", "dots"), name = el("span", "tagname");
  dots.setAttribute("role", "group"); dots.setAttribute("aria-label", "Tags"); dots.hidden = true; field.setAttribute("aria-expanded", "false");
  const draw = () => {
    field.replaceChildren(...(at.tags.length ? at.tags.map((t) => { const s = el("span", "token", t); s.dataset.tag = t.toLowerCase(); return s; }) : [el("span", "hint", "Add Tags\u2026")]));
    field.setAttribute("aria-label", at.tags.length ? `Tags: ${at.tags.join(", ")}` : "Add Tags");
    for (const d of dots.querySelectorAll("button")) d.setAttribute("aria-checked", String(at.tags.includes(d.dataset.name)));
    tint();
  };
  redraw.tags = draw;
  const set = async (t) => {
    const old = at.tags;
    at.tags = old.includes(t) ? old.filter((x) => x !== t) : [...old, t]; draw();
    try { await call("tags_set", { paths: [at.path], tags: at.tags }); good(); } catch (e) { at.tags = old; draw(); fail(e, "The tag could not be saved. Try again."); }
  };
  const show = (on) => { dots.hidden = !on; field.setAttribute("aria-expanded", String(on)); box.classList.toggle("open", on); if (on) (dots.querySelector('[aria-checked="true"]') ?? dots.querySelector("button")).focus({ focusVisible: false }); };
  for (const t of COLORS) {
    const d = button("dot"); d.dataset.tag = t.toLowerCase(); d.dataset.name = d.ariaLabel = t; d.setAttribute("role", "checkbox"); d.append(el("i"));
    d.addEventListener("click", () => set(t));
    for (const [e, text] of [["pointerenter", t], ["focus", t], ["pointerleave", ""], ["blur", ""]]) d.addEventListener(e, () => { name.textContent = text; });
    dots.append(d);
  }
  dots.append(name);
  dots.addEventListener("keydown", (e) => {
    const all = [...dots.querySelectorAll("button")], i = all.indexOf(document.activeElement), to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: 6 }[e.key];
    if (to != null) { e.preventDefault(); all[(to + 7) % 7].focus(); } else if (e.key === "Escape") { e.preventDefault(); show(false); field.focus(); }
  });
  field.addEventListener("click", () => show(dots.hidden));
  addEventListener("pointerdown", (e) => { if (!dots.hidden && !box.contains(e.target)) show(false); });
  // While it gets another name the list may have the new path before this page does.
  on("tags-changed", (all) => { marks = all; at.tags = kept() ?? (busy ? at.tags : []); draw(); });
  box.append(field, dots); draw();
  return box;
}

const sizeWords = (size, disk, count) => `${size ? `${nice.format(size)} bytes` : "Zero bytes"}${disk ? ` (${bytes(disk)}${at?.is_drive ? "" : " on disk"})` : ""}${count == null ? "" : ` for ${nice.format(count)} ${count === 1 ? "item" : "items"}`}`;
function mark(id, label, key, on, why) {
  const row = el("label", "check"), b = button("tick"); b.setAttribute("role", "checkbox"); b.setAttribute("aria-checked", String(on)); b.id = id; row.title = why; b.disabled = !at.may_mark;
  b.addEventListener("click", async () => {
    const to = b.ariaChecked !== "true";
    b.setAttribute("aria-checked", String(to));
    try { await call("info_mark", { path: at.path, [key]: to }); good(); again(); } catch (e) { b.setAttribute("aria-checked", String(!to)); fail(e, "This could not be changed."); }
  });
  row.append(b, el("span", "", label));
  return row;
}
function general() {
  const facts = () => {
    const where = el("span", "where");
    at.place.forEach((p, i) => { if (i) where.append("\u00a0", el("i", "by"), " "); where.append(p); });
    return table([["Kind", at.type_name], ["Format", at.format], ["Capacity", at.capacity && bytes(at.capacity)], ["Available", at.free == null ? null : bytes(at.free)],
      [at.is_drive ? "Used" : "Size", at.size == null ? "Calculating\u2026" : sizeWords(at.size, at.on_disk, at.items), "bytes"], ["Where", at.place.length ? where : null], ["Created", at.created && when(at.created, clock24)], ["Modified", at.modified && when(at.modified, clock24)]]);
  };
  const parts = [facts()];
  redraw.general = () => { const now = facts(); parts[0].replaceWith(now); parts[0] = now; };
  if (!at.is_drive) { const c = el("div", "checks"); c.append(mark("hidden", "Hidden", "hidden", at.hidden, "Not shown in folders")); if (!at.is_dir) c.append(mark("locked", "Locked", "locked", at.read_only, "Read only: it cannot be changed or replaced by a program")); parts.push(c); }
  return fold("general", "General", parts);
}
async function count(paths) {
  const show = (c, done) => {
    const size = document.getElementById("size"), long = document.getElementById("bytes");
    for (const e of [size, long]) e?.classList.toggle("num", !done);   // while it counts the digits stand still
    if (size) size.textContent = bytes(c.size) + (done ? "" : "\u2026"); if (long) long.textContent = done ? sizeWords(c.size, c.on_disk, c.files + c.folders) : `Calculating\u2026 ${bytes(c.size)}`;
    if (done && at) { at.counted = { size: c.size, on_disk: c.on_disk, items: c.files + c.folders }; Object.assign(at, at.counted); }
  };
  on("info-count", (c) => { if (!count.done) show(c, false); });
  try { const c = await call("info_count", { paths }); count.done = true; show(c, true); } catch (e) { count.done = true; for (const id of ["size", "bytes"]) { const e = document.getElementById(id); if (e) e.textContent = "--"; } fail(e, "The size could not be found."); }
}

function naming() {
  const field = el("input", "field"), ask = el("div", "sure"); field.type = "text"; field.value = at.name; field.spellcheck = false; field.maxLength = 255; field.ariaLabel = "Name and extension"; ask.hidden = true; ask.setAttribute("role", "alert");
  const back = () => { field.value = at.name; ask.hidden = true; };
  redraw.name = () => { if (document.activeElement !== field || field.value.trim() === at.name) back(); };
  const save = async (sure = false) => {
    const name = field.value.trim();
    if (busy) return;
    if (!name || name === at.name || at.binned) return back();
    const [old, now] = [endingOf(at.name), endingOf(name)];
    if (!sure && !at.is_dir && old !== now) {
      const say = (e) => e ? `\u201c${e}\u201d` : "no ending", keep = button("btn", old ? `Keep ${old}` : "Keep It"), use = button("btn", now ? `Use ${now}` : "Remove It");
      keep.addEventListener("click", () => { const v = field.value.trim(); field.value = v.slice(0, stemLength(v)) + at.name.slice(stemLength(at.name)); save(true); }); use.addEventListener("click", () => save(true));
      ask.replaceChildren(el("p", "", `Change the ending from ${say(old)} to ${say(now)}? Another program may open the file then.`), keep, use); ask.hidden = false;
      return keep.focus({ focusVisible: false });
    }
    busy = true; ask.hidden = true;
    try {
      const [path] = await call("file_do", { what: "rename-whole", paths: [at.path], to: null, name });
      good(); follow(path); field.value = at.name;
    } catch (e) { back(); if (e) fail(e, "It could not be renamed."); }
    busy = false;
  };
  // The question was about another ending.
  field.addEventListener("input", () => { ask.hidden = true; });
  field.addEventListener("keydown", (e) => { if (e.isComposing) return; if (e.key === "Enter") { e.preventDefault(); save(); } else if (e.key === "Escape") { e.preventDefault(); back(); field.blur(); } });
  field.addEventListener("focus", () => field.setSelectionRange(0, at.is_dir ? field.value.length : stemLength(field.value)));
  field.addEventListener("blur", (e) => { if (!ask.contains(e.relatedTarget) && ask.hidden) save(); });
  ask.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.preventDefault(); back(); } });
  return fold("name", "Name & Extension", [field, ask]);
}
function comments() {
  const text = el("textarea", "field note"); text.value = at.note; text.ariaLabel = "Comments"; text.maxLength = 4000; text.rows = 3; text.spellcheck = false;
  let kept = at.note, timer;
  const save = async () => { clearTimeout(timer); const note = text.value; if (note === kept) return; try { await call("info_note", { path: at.path, note }); kept = note; good(); } catch (e) { fail(e, "The comment could not be saved. Try again."); } };
  text.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(save, 700); }); text.addEventListener("blur", save);
  addEventListener("pagehide", save);
  text.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.preventDefault(); text.blur(); } else if (e.ctrlKey && e.key.toLowerCase() === "w") save(); });
  return fold("comments", "Comments", [text]);
}

// ---------- which program opens it ----------
let list = null;
const away = (e) => { if (list && !list.contains(e.target)) shut(); };
function shut(back = false) { if (!list) return; const from = list.from; list.remove(); list = null; removeEventListener("pointerdown", away, true); from.setAttribute("aria-expanded", "false"); if (back) from.focus(); }
function choose(from, chosen, pick) {
  if (list) return shut();
  list = el("div", "list"); list.from = from; list.setAttribute("role", "listbox"); list.ariaLabel = "Programs"; from.setAttribute("aria-expanded", "true");
  for (const p of more.programs) { const b = button("one"); b.setAttribute("role", "option"); b.setAttribute("aria-selected", String(p === chosen)); b.append(icon(p.icon, 16), el("span", "cut", p.name + (p.main ? " (default)" : ""))); b.addEventListener("click", () => { shut(true); pick(p); }); list.append(b); }
  frame.append(list);
  const r = from.getBoundingClientRect(), f = frame.getBoundingClientRect(), high = Math.min(list.offsetHeight, f.height - 16);
  Object.assign(list.style, { left: "12px", right: "12px", maxHeight: f.height - 16 + "px", top: Math.max(8, Math.min(r.top - f.top - 4, f.height - high - 8)) + "px" });
  list.addEventListener("keydown", (e) => {
    const all = [...list.children], i = all.indexOf(document.activeElement), to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
    if (to != null) { e.preventDefault(); all[(to + all.length) % all.length].focus(); } else if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); shut(true); }
  });
  addEventListener("pointerdown", away, true);
  (list.querySelector('[aria-selected="true"]') ?? list.firstElementChild)?.focus({ focusVisible: false });
}
function opening() {
  const box = el("div", "with");
  redraw.programs = () => {
    if (!more) return box.replaceChildren(el("p", "quiet", "Looking\u2026"));
    const now = more.programs.find((p) => at.app && p.id === at.app) ?? more.programs.find((p) => p.main) ?? more.programs[0], b = button("popb pick"), all = button("btn", "Change All\u2026");
    b.setAttribute("aria-haspopup", "listbox"); b.setAttribute("aria-expanded", "false"); b.disabled = !now;
    if (now) b.append(icon(now.icon, 16), el("span", "cut", now.name)); else b.append(el("span", "cut", "Nothing yet"));
    b.addEventListener("click", () => choose(b, now, async (p) => { const old = at.app; at.app = p.main ? "" : p.id; redraw.programs(); try { await call("info_app", { path: at.path, id: at.app }); good(); } catch (e) { at.app = old; redraw.programs(); fail(e, "The program could not be changed."); } }));
    all.addEventListener("click", async () => { try { await call("info_choose", { path: at.path }); good(); } catch (e) { if (e) fail(e, "The choice of Windows did not open."); } load(); });
    box.replaceChildren(b, el("p", "quiet", now ? "The Finder opens this one file with it. For all files of this kind:" : "Choose a program for all files of this kind:"), all);
  };
  redraw.programs();
  return fold("with", "Open with", [box]);
}

function preview() {
  const box = el("div", "look"), full = !at.is_dir && !at.online_only && ["image", "video", "pdf"].includes(at.kind);
  return fold("preview", "Preview", [box], () => {
    if (box.firstChild) return;
    const small = () => { const i = face(128); i.classList.add("plain"); return i; };
    if (!full) return box.append(small());
    const i = el("img", at.kind); i.alt = ""; i.draggable = false;
    i.addEventListener("error", () => i.replaceWith(small()), { once: true });
    i.src = live ? thumbUrl(at.path, 540) : samples.picture(at.path, false, true); box.append(i);
  });
}

const PEOPLE = { one: "M8 7.6a2.8 2.8 0 1 0 0-5.600 2.800 2.800 0 0 0 0 5.600zM2.600 14c0-3 2.300-4.900 5.400-4.900s5.400 1.900 5.400 4.900z", many: "M5.600 7.900a2.400 2.400 0 1 0 0-4.800 2.400 2.400 0 0 0 0 4.800zM1 13.600c0-2.700 1.900-4.300 4.600-4.300s4.600 1.600 4.600 4.300zM11 7.900a2.200 2.200 0 1 0-1.300-4c.5.9.5 2.200 0 3.200.4.500.8.8 1.300.8zM11.500 13.600H15c0-2.500-1.500-4.200-3.900-4.200-.5 0-.9 0-1.300.2 1 .9 1.600 2.300 1.700 4z" };
function sharing() {
  const box = el("div", "rights");
  redraw.rights = () => {
    if (!more) return box.replaceChildren(el("p", "quiet", "Looking\u2026"));
    const t = el("table"), row = (cells, tag) => { const r = el("tr"); r.append(...cells.map((c) => { const d = el(tag); c instanceof Node ? d.append(c) : d.textContent = c; return d; })); return r; };
    const headRow = el("thead"), rows = el("tbody"); headRow.append(row(["Name", "Privilege"], "th"));
    for (const r of more.rights) {
      const who = el("span", "who"), s = document.createElementNS("http://www.w3.org/2000/svg", "svg"), p = document.createElementNS(s.namespaceURI, "path");
      s.setAttribute("viewBox", "0 0 16 16"); s.setAttribute("aria-hidden", "true"); p.setAttribute("d", ["me", "person"].includes(r.who) ? PEOPLE.one : PEOPLE.many); s.append(p); who.append(s, el("span", "cut", r.name)); who.title = r.name;
      rows.append(row([who, r.can], "td"));
    }
    t.append(headRow, rows); box.replaceChildren(el("p", "", more.mine), ...(more.rights.length ? [t] : []));
  };
  redraw.rights();
  return fold("rights", "Sharing & Permissions", [box]);
}

let load = () => {}, again = () => {};
/** `name`: the one it had before it went into the bin. */
async function single({ paths: [path], names: [name] = [], binned = false }, setTitle) {
  const facts = el("div", "facts"), all = el("div", "info"), draw = () => {
    const rows = more ? [...more.facts, ...(at.opened ? [["Last opened", when(at.opened, clock24)]] : [])] : [];
    facts.replaceChildren(rows.length ? table(rows) : el("p", "none", more ? "--" : "\u2026"));
  };
  titled = setTitle;
  try { at = await call("info", { path }); } catch (e) { document.title = "Info"; setTitle("Info"); all.append(oops); page.replaceChildren(all); fail(e, "This item could not be read."); return; }
  at.binned = binned || inBin(path); if (at.binned && name) at.name = name;
  draw(); named();
  const [marked, ...written] = outside = at.is_drive ? [] : [tags(), naming(), comments()];
  dress();
  all.append(head(), ...(marked ? [marked] : []), oops, general(), fold("more", "More Info", [facts]), ...written, ...(at.is_dir ? [] : [opening()]), preview(), sharing());
  page.replaceChildren(all);
  load = async () => { try { more = await call("info_more", { path: at.path }); } catch (e) { more = { facts: [], mine: "", rights: [], programs: [] }; fail(e, "Not everything about this could be read."); } draw(); redraw.programs?.(); redraw.rights(); };
  // What may have changed with a mark or a name: rights, dates.
  again = () => { load(); };
  on("files-went", went);
  const read = load();
  if (at.is_dir && !at.is_drive) count([at.path]);
  await Promise.race([read, new Promise((r) => setTimeout(r, 400))]);   // it comes up whole, unless the disk is slow
}

/** Too many for a window each. */
function several(paths, setTitle) {
  setTitle("Multiple Item Info");
  const all = el("div", "info many"), top = el("div", "top"), size = el("span", "size", "\u2026"); size.id = "size";
  top.append(icon(paths[0], 32), el("b", "name", `${nice.format(paths.length)} items`), size, el("span", "date", "Chosen in the Finder"));
  all.append(top, oops, fold("general", "General", [table([["Kind", "Several items"], ["Size", "Calculating\u2026", "bytes"]])])); page.replaceChildren(all);
  count(paths);
}

export async function show(where, arg, { setTitle }) {
  page = where; frame = document.getElementById("frame"); document.body.classList.add("infos");
  const names = ["general", "more", "name", "comments", "with", "preview", "rights"], every = (on) => { for (const n of names) folds[n]?.(on); keep(); };
  lights("Close", { label: "Close All Sections", sign: "minus", run: () => every(false) }, { label: "Open All Sections", sign: "zoom", run: () => every(true) });
  const { paths = [], names: called, binned } = (samples ? await call("small_start") : { arg }).arg ?? {};
  const only = (i) => ({ paths: [paths[i]], ...(binned ? { names: [called?.[i] ?? ""], binned } : {}) });
  clock24 = !!(await call("get_settings").catch(() => null))?.clock24;
  if (!paths.length) { setTitle("Info"); const all = el("div", "info"); all.append(oops); page.replaceChildren(all); fail("Choose something first."); }
  else if (paths.length > MOST || (paths.length > 6 && !live)) several(paths, setTitle);
  else { for (let i = 1; i < paths.length; i++) call("small_open", { what: "info", arg: only(i) }).catch((e) => fail(e, "Another window did not open.")); await single(only(0), setTitle); }
  new ResizeObserver(fit).observe(page.firstElementChild); fit();
}

// The four views of the Finder. This file holds what they share: drawing only what is seen, pictures, selection, lasso, renaming, dragging, keys.
// A view (icons-view.js, list-view.js, ...) builds one or more panes and says what a cell looks like.
import { glyph } from "../icons.js";
import { gridLayout, newSel, pick, lassoed, typed, nameLines, cutMiddle, stemLength, sortEntries, groupEntries, parentOf, same, mayDrop, diskOf } from "./select.js";
import { iconsView } from "./icons-view.js";
import { listView } from "./list-view.js";
import { columnsView } from "./columns-view.js";
import { galleryView } from "./gallery-view.js";
import { pane } from "./pane.js";
/** The nearest place on whole pixels of the screen: a picture between two of them is not sharp. */
export const whole = (n) => Math.round(n * devicePixelRatio) / devicePixelRatio;

const VIEWS = { icons: iconsView, list: listView, columns: columnsView, gallery: galleryView };
export const div = (cls, ...kids) => { const e = document.createElement("div"); e.className = cls; e.append(...kids); return e; };
export const span = (cls, ...kids) => { const e = document.createElement("span"); e.className = cls; e.append(...kids); return e; };
export const sign = (name, cls = "") => { const i = document.createElement("i"); i.className = "ic " + cls; i.textContent = glyph(name); i.setAttribute("aria-hidden", "true"); return i; };
export const image = () => { const i = new Image(); i.alt = ""; i.draggable = false; i.decoding = "async"; return i; };
export const nameSpan = (cls) => { const s = span("v-name " + cls); s.dir = "auto"; return s; };
/** Coloured dots of the tags of a file. */
export const dots = () => { const s = span("v-dots"); s.setAttribute("aria-hidden", "true"); s.hidden = true; return s; };
export const only = (path) => ({ set: new Set([path]), anchor: path, lead: path });
export const sentence = (e) => String(e?.message ?? e ?? "") || "This folder cannot be shown.";
const PHOTO = ["image", "video", "pdf"];
export const showsItself = (e) => PHOTO.includes(e.kind) && !e.online_only;
const oneLine = (s) => s.replace(/[\t\n\v\f\r\u0085\u2028\u2029]+/g, " ");
const calm = matchMedia("(prefers-reduced-motion: reduce)");
let panes = 0;

/** At most `limit` pictures load at once, and only as long as somebody wants to see them. */
function pictures(limit = 8, keep = 400) {
  const jobs = new Map(), kept = new Map(), bad = new Set(); let busy = 0, held = 0;
  const show = (img, url, ok, im) => { img.src = url; if (im.naturalHeight) img.parentNode?.style.setProperty("--shape", (im.naturalWidth / im.naturalHeight).toFixed(3)); ok?.(); };
  const pump = () => { if (!held) for (const j of [...jobs.values()]) { if (busy >= limit) break; if (!j.im) start(j); } };
  const start = (j) => {
    const im = j.im = new Image(); busy++;
    const end = (good) => {
      busy--; jobs.delete(j.url); im.onload = im.onerror = null;
      // Kept pictures stay in the browser's memory: coming back to them costs nothing.
      if (good) { kept.set(j.url, im); if (kept.size > keep) kept.delete(kept.keys().next().value); } else bad.add(j.url);
      for (const [img, w] of [...j.wants]) { img.job = null; if (good) show(img, j.url, w.ok, im); else { img.removeAttribute("src"); w.fail?.(); } }
      pump();
    };
    im.onload = () => end(true); im.onerror = () => end(false); im.src = j.url;
  };
  const cancel = (j) => { if (!j.im) return; j.im.onload = j.im.onerror = null; j.im.src = ""; busy--; };
  const leave = (img) => {
    const j = img.job; if (!j) return;
    img.job = null; j.wants.delete(img);
    if (!j.wants.size) { jobs.delete(j.url); cancel(j); pump(); }
  };
  return {
    /** `stay`: it is the same picture in another size, so the old one stands until this one is there. */
    ask(img, url, fail, ok, stay = false) {
      if (img.want === url && (img.job || img.hasAttribute("src"))) return;
      leave(img); img.want = url; if (!stay) img.removeAttribute("src");
      if (bad.has(url)) { img.removeAttribute("src"); return fail?.(); }
      const im = kept.get(url);
      if (im) { kept.delete(url); kept.set(url, im); return show(img, url, ok, im); }
      let j = jobs.get(url); if (!j) jobs.set(url, j = { url, wants: new Map(), im: null });
      j.wants.set(img, { fail, ok }); img.job = j; pump();
    },
    drop(img) { leave(img); img.want = img.of = null; img.removeAttribute("src"); },
    /** While the list flies by nothing is asked for: it would be gone before it came. */
    hold() { clearTimeout(held); held = setTimeout(() => { held = 0; pump(); }, 80); },
    again() { bad.clear(); },
    stop() { clearTimeout(held); held = -1; for (const j of jobs.values()) cancel(j); jobs.clear(); kept.clear(); },
  };
}

/** `api.may(entry)`, only for the panels that choose files for other programs (chooser.js): false for what cannot be chosen there, it is drawn
 *  pale. `api.one()`: only one at a time. `api.refused(entry)`: somebody tried. */
export function createViews(host, api) {
  const off = new AbortController(), listen = (t, name, fn, more) => t.addEventListener(name, fn, { signal: off.signal, ...more });
  const area = div("v-area"), root = div("fv", area); host.append(root);
  const c = { api, root: area, folder: null, opts: { view: "icons", sort: { by: "name", down: false }, group: false, size: 64, preview: false, about: true, paneW: 300 }, pics: pictures(), large: pictures(2, 2), active: null, now: () => Date.now() / 1000, calm: () => calm.matches };
  const renames = new Map();   // path -> { name, path, done }: the new name is shown at once and stays when the folder says so
  let view = null, edit = null, press = null, lasso = null, drop = null, told = "", slow = 0, sizing = 0, awake = 0, last = null, word = { s: "", t: 0 }, deaf = 0, today = new Date().toDateString();

  // ---------- words that fit ----------
  const ctx = document.createElement("canvas").getContext("2d"), wide = new Map(), cuts = new Map(); let face = "", weight = 400;
  const measure = (px) => (s) => {
    const k = px + s; let w = wide.get(k);
    if (w === undefined) { if (!face) { const s = getComputedStyle(root); face = s.fontFamily; weight = s.fontWeight; } ctx.font = `${weight} ${px}px ${face}`; w = ctx.measureText(s).width; if (wide.size > 20000) wide.clear(); wide.set(k, w); }
    return w;
  };
  c.name = (e) => renames.get(e.path)?.name ?? e.name;
  const may = (r) => !!r?.entry && (!api.may || api.may(r.entry));
  /** The first row of a pane that can be chosen. */
  c.first = (p) => p.rows.find(may)?.key;
  /** Null: nothing of it can be chosen, so everything stays as it is. */
  const sift = (p, sel) => {
    if (!api.may) return sel;
    let set = [...sel.set].filter((k) => may(p.rows[p.at.get(k)])); if (sel.set.size && !set.length) { api.refused?.(p.rows[p.at.get(sel.lead)]?.entry); return null; }
    if (set.length > 1 && api.one?.()) set = [set.includes(sel.lead) ? sel.lead : set[0]];
    return { ...sel, set: new Set(set) };
  };
  /** Writes a name into `el`, cut in its middle where it does not fit. */
  c.fit = (el, name, width, px, lines = 1) => {
    name = oneLine(name);
    const k = `${px}/${width}/${lines}/${name}`; if (el.said === k) return;
    let l = cuts.get(k);
    if (!l) { l = lines > 1 ? nameLines(name, width, measure(px)) : [cutMiddle(name, width, measure(px))]; if (cuts.size > 5000) cuts.clear(); cuts.set(k, l); }
    el.said = k; el.replaceChildren(l[0], ...(l[1] ? [document.createElement("br"), l[1]] : []));
    l.at(-1).includes("\u2026") && !name.includes("\u2026") ? el.title = name : el.removeAttribute("title");
  };
  /** The picture of an entry into `img`: what a photo, film or PDF shows, else its icon, else a plain sheet drawn by css. Sizes in css px:
   *  an icon as large as it is drawn, or it is not sharp; a photo in steps, so that it is made once for many sizes. */
  c.picture = (img, e, px, { photos = PHOTO, ok, from = c.pics } = {}) => {
    const box = img.parentNode, size = [16, 32, 64, 128, 256, 512].find((n) => n >= px) ?? 1024, seen = photos.includes(e.kind) && !e.online_only, of = `${e.path}|${e.modified}`, stay = img.of === of && img.hasAttribute("src");
    if (stay && sizing) return;   // the slider moves: the sizes on the way are not asked for
    img.of = of;
    const icon = () => { box.classList.remove("photo", "page"); from.ask(img, api.icon(e, px), () => { box.classList.add("none"); ok?.(); }, ok, stay); };
    box.classList.remove("none"); box.classList.toggle("photo", seen); box.classList.toggle("page", seen && e.kind === "pdf");
    seen ? from.ask(img, api.thumb(e, size), icon, ok, stay) : icon();
  };
  c.tags = (e) => api.tags?.(e.path) ?? [];
  c.tagWords = (e) => { const t = c.tags(e); return t.length ? `, tagged ${t.join(", ")}` : ""; };
  /** Fills the dots of a cell, three at most; the answer is how many. */
  c.dots = (el, e) => {
    const t = c.tags(e).slice(0, 3), k = t.join(); el.hidden = !t.length;
    if (el.said !== k) { el.said = k; el.replaceChildren(...t.map((name) => { const i = document.createElement("i"); i.dataset.tag = name.toLowerCase(); return i; })); }
    return t.length;
  };
  /** A folder takes the colour of its tag. */
  c.tint = (img, e) => { const t = e.is_dir ? c.tags(e)[0] : null, d = img.parentNode.dataset; t ? d.tint = t.toLowerCase() : delete d.tint; };
  /** Entries as rows and blocks, sorted and grouped as asked. `below` adds what is open under one. */
  c.rows = (items, below) => {
    const rows = [], blocks = [], sorted = sortEntries(items, c.opts.sort);
    for (const g of c.opts.group ? groupEntries(sorted, c.opts.sort, c.now()) : [{ name: null, items: sorted }]) {
      const from = rows.length;
      for (const e of g.items) { rows.push({ key: e.path, entry: e, depth: 0, parent: null }); below?.(rows, e, 1); }
      blocks.push({ name: g.name, from, to: rows.length });
    }
    return [rows, blocks];
  };

  // ---------- a pane: a scrolled ground with cells, of which only the seen ones exist ----------
  /** o: { cls, role, item, label, grid(w, h, count, scroll bar) -> numbers for gridLayout, make(cell), fill(cell, row, i, pane), hot: [ix, iy], nameBox(rect, row), type, lines, across, stripes, path() } */
  c.pane = (o) => {
    const el = div("v-pane scroll " + o.cls), body = div("v-body"), cells = new Map(), pool = [], heads = [], blanks = [], id = "v" + ++panes;
    const gone = new AbortController(); let made = 0, dirty = true, was = 0, moved = false;
    const p = { o, el, body, rows: [], blocks: [], at: new Map(), sel: newSel(), lay: null, w: 0, h: 0, cells };
    el.pane = p; el.append(body); el.tabIndex = 0; el.setAttribute("role", o.role ?? "listbox"); el.setAttribute("aria-multiselectable", "true"); if (o.across) el.setAttribute("aria-orientation", "horizontal"); el.setAttribute("aria-label", o.label ?? "Files");
    const box = () => { p.w = el.clientWidth; p.h = el.clientHeight; };
    const place = () => { p.lay = gridLayout(p.blocks, o.grid(p.w, p.h, p.rows.length, el.offsetWidth - p.w)); if (o.across) body.style.width = p.lay.width + "px"; else body.style.height = p.lay.height + "px"; dirty = true; };
    /** Something that stays where it is on the screen when the rows around it change: the chosen one, else the first in sight. */
    const hold = (first) => {
      if (!p.lay || !p.rows.length || !(el.scrollTop > 0)) return null;
      const seen = p.lay.within(0, el.scrollTop, p.w, el.scrollTop + p.h).filter((i) => p.rows[i]?.entry), mine = edit?.pane === p ? edit.path : p.sel.lead;
      const i = seen.find((i) => p.rows[i].key === mine) ?? (first ? seen.find((i) => p.lay.rect(i).y >= el.scrollTop) : undefined);
      return i === undefined ? null : { key: p.rows[i].key, dy: p.lay.rect(i).y - el.scrollTop };
    };
    const back = (k) => { const i = k ? p.at.get(k.key) : undefined; if (i === undefined) return; const y = Math.round(p.lay.rect(i).y - k.dy); if (Math.abs(y - el.scrollTop) > 1) el.scrollTop = y; };
    /** Chosen files that were renamed are still chosen, those that are gone are not. */
    const heal = (had) => {
      const now = (path) => {
        if (path == null || p.at.has(path)) return path;
        const r = renames.get(path), dir = parentOf(path); if (!r) return null;
        return p.rows.find((x) => x.entry && !had.has(x.key) && (same(x.key, r.path) || x.entry.name === r.name && same(parentOf(x.key), dir)))?.key ?? null;
      };
      const lead = now(p.sel.lead); moved = lead !== null && lead !== p.sel.lead;
      p.sel = { set: new Set([...p.sel.set].map(now).filter((x) => x !== null)), anchor: now(p.sel.anchor), lead };
      for (const [path, r] of renames) if (r.done && had.has(path)) renames.delete(path);
    };
    p.set = (rows, blocks, { keep = false, first = true } = {}) => {
      if (!p.w) box();
      const k = keep && hold(first), had = p.at;
      p.rows = rows; p.blocks = blocks; p.at = new Map(rows.map((r, i) => [r.key, i]));
      if (keep) heal(had); else { p.sel = newSel(); el.scrollTop = el.scrollLeft = 0; }
      place(); if (k) back(k); else if (keep && !first && !edit) el.scrollTop = 0;
      p.render();
      if (moved) { moved = false; p.reveal(p.at.get(p.sel.lead)); }
      if (edit?.pane === p) p.at.has(edit.path) ? edit.place() : edit.end(false);
    };
    const take = (key) => {
      let cell = pool.pop();
      if (!cell) { cell = div("v-cell"); cell.id = `${id}-${made++}`; cell.setAttribute("role", o.item ?? "option"); o.make(cell); cell.imgs = [...cell.querySelectorAll("img")]; body.append(cell); }
      cell.hidden = false; cells.set(key, cell); return cell;
    };
    const free = (key, cell) => { cells.delete(key); cell.row = null; cell.hidden = true; for (const img of cell.imgs) c.pics.drop(img); pool.push(cell); };
    const around = () => {
      const named = o.across ? [] : p.lay.blocks.filter((b) => b.name != null), n = o.stripes && !named.length ? Math.max(0, Math.ceil((p.h - p.lay.height) / p.lay.g.rowH)) : 0;
      while (heads.length < named.length) { const h = div("v-head"); h.setAttribute("role", "presentation"); heads.push(h); body.append(h); }
      heads.forEach((h, k) => { const b = named[k]; h.hidden = !b; if (b) { h.textContent = b.name; h.style.transform = `translateY(${b.y}px)`; } });
      while (blanks.length < n) { const b = div("v-blank"); blanks.push(b); body.append(b); }
      blanks.forEach((b, k) => { const i = p.rows.length + k; b.hidden = k >= n; b.classList.toggle("odd", i % 2 === 1); b.style.transform = `translateY(${p.lay.g.y + i * p.lay.g.rowH}px)`; });
    };
    p.render = () => {
      if (!p.lay) return;
      const t = el.scrollTop, l = el.scrollLeft, over = o.across ? [60, 0] : [0, Math.min(p.lay.g.rowH, 120)];
      const seen = p.lay.within(l - over[0], t - over[1], l + p.w + over[0], t + p.h + over[1]), need = new Set(seen.map((i) => p.rows[i].key));
      for (const [k, cell] of cells) if (!need.has(k)) free(k, cell);
      for (const i of seen) {
        const row = p.rows[i], old = cells.get(row.key); if (old && !dirty) continue;
        const cell = old ?? take(row.key), r = p.lay.rect(i); cell.row = row; cell.at = i;
        cell.style.cssText = `transform:translate(${whole(r.x)}px,${whole(r.y)}px);width:${p.o.fit?.(r.w) ?? Math.round(r.w)}px;height:${r.h}px`;
        cell.setAttribute("aria-setsize", p.rows.length); cell.setAttribute("aria-posinset", i + 1);
        o.fill(cell, row, i, p); if (api.may) { const off = !!row.entry && !may(row); cell.classList.toggle("off", off); off ? cell.setAttribute("aria-disabled", "true") : cell.removeAttribute("aria-disabled"); }
      }
      if (dirty) around();
      dirty = false; p.paint();
    };
    p.paint = () => {
      const s = p.sel, r = p.rows, over = drop?.pane === p; let lead = "";
      for (const [k, cell] of cells) {
        const on = s.set.has(k), g = cell.classList, i = cell.at;
        g.toggle("sel", on); g.toggle("up", on && i > 0 && s.set.has(r[i - 1].key)); g.toggle("dn", on && i + 1 < r.length && s.set.has(r[i + 1].key));
        g.toggle("lead", !on && k === s.lead); g.toggle("drop", over && drop.key === k); g.toggle("edit", edit?.pane === p && edit.path === k);
        if (cell.row.entry) cell.setAttribute("aria-selected", on);
        if (k === s.lead) lead = cell.id;
      }
      lead ? el.setAttribute("aria-activedescendant", lead) : el.removeAttribute("aria-activedescendant");
      el.classList.toggle("bare", !s.set.size); el.classList.toggle("still", c.active !== p); el.classList.toggle("drop", over && drop.key === null);
    };
    /** Everything again, for other sizes, fonts or names. */
    p.again = () => { if (!p.lay || !el.clientWidth) return;   /* a tab in the back has no size */ box(); const k = hold(true); place(); back(k); p.render(); if (edit?.pane === p) edit.place(); };
    p.reveal = (i) => {
      const r = p.lay.rect(i), b = p.lay.blocks.find((x) => x.from === i);
      if (o.across) { if (r.x < el.scrollLeft + r.w || r.x + 2 * r.w > el.scrollLeft + p.w) el.scrollLeft = r.x + r.w / 2 - p.w / 2; }
      else { const top = i === 0 ? 0 : b ? b.y : r.y - 2, low = r.y + r.h + 4; if (top < el.scrollTop) el.scrollTop = top; else if (low > el.scrollTop + p.h) el.scrollTop = low - p.h; }
      p.render();
    };
    p.find = (path) => { if (p.at.has(path)) return path; for (const k of p.at.keys()) if (same(k, path)) return k; return null; };
    el.addEventListener("scroll", () => { const at = o.across ? el.scrollLeft : el.scrollTop; if (Math.abs(at - was) > (o.across ? p.w : p.h) * .7) c.pics.hold(); was = at; p.render(); }, { passive: true, signal: gone.signal });
    const eye = new ResizeObserver(() => { if (el.clientWidth !== p.w || el.clientHeight !== p.h) p.again(); });
    eye.observe(el);
    p.stop = () => {
      eye.disconnect(); gone.abort(); if (edit?.pane === p) edit.end(false); if (lasso?.p === p) endLasso(); if (press?.p === p) press = null; if (drop?.pane === p) aim(null);
      for (const cell of cells.values()) for (const img of cell.imgs) c.pics.drop(img);
      cells.clear(); el.remove();
    };
    return p;
  };

  // ---------- selection ----------
  const chosen = () => { const p = c.active; return p ? p.rows.filter((r) => r.entry && p.sel.set.has(r.key)).map((r) => r.entry) : []; };
  const tell = () => { const list = chosen(), k = list.map((e) => e.path).join("\n"); if (k !== told) { told = k; api.changed?.(list); } facts(list); };
  // ---------- the pane at the right: always in the gallery, elsewhere when asked for ----------
  let side = null, grip = null;
  const facts = (list = chosen(), force) => {
    if (!side) return; const f = c.folder;
    side.show(list.length || c.opts.view === "gallery" || !f ? list : [{ path: f.path, name: f.name, kind: "folder", type_name: "Folder", is_dir: true, size: null, modified: 0, created: 0 }], force);
  };
  function beside() {
    const { view, preview, about, paneW } = c.opts, big = view !== "gallery", on = big ? preview && view !== "columns" : about, kind = on ? String(big) : "";
    if (kind !== (side?.kind ?? "")) {
      side?.stop(); grip?.remove(); side = grip = null;
      if (on) { side = pane(c, { big }); side.kind = kind; root.append(side.el); }
      if (on && big) {
        grip = div("v-grip"); grip.setAttribute("aria-hidden", "true"); side.el.append(grip);
        grip.onpointerdown = (e) => { if (e.button) return; e.preventDefault(); grip.setPointerCapture(e.pointerId); const from = e.clientX + side.el.offsetWidth; grip.onpointermove = (m) => { c.opts.paneW = Math.round(Math.max(220, Math.min(root.clientWidth - 240, from - m.clientX))); root.style.setProperty("--pane-w", c.opts.paneW + "px"); }; };
        grip.onpointerup = grip.onpointercancel = () => { if (grip.onpointermove) api.paneW?.(c.opts.paneW); grip.onpointermove = null; };
      }
    }
    root.style.setProperty("--pane-w", (big ? paneW : 250) + "px");
  }
  c.choose = (p, sel, scroll = true) => {
    if (!(sel = sift(p, sel))) return;
    const before = c.active, i = p.at.get(sel.lead); p.sel = sel; c.active = p;
    if (before !== p) before?.paint();
    scroll && i !== undefined ? p.reveal(i) : p.paint();
    if (!lasso) view.chosen?.(p);
    tell();
  };
  const selectPaths = (paths, scroll = true) => {
    for (const p of view.panes()) {
      const keys = paths.map(p.find).filter((x) => x !== null);
      if (keys.length || !paths.length) return c.choose(p, keys.length ? { set: new Set(keys), anchor: keys[0], lead: keys[0] } : newSel(), scroll);
    }
  };
  const openAll = (list, how = {}) => { for (const e of list) api.open?.(e, how); };
  /** Tells the frame which folder new things belong to: in columns not always the one that was shown. */
  c.at = (path) => { if (c.told !== path) { c.told = path; host.dispatchEvent(new CustomEvent("finder-at", { detail: { path } })); } };

  // ---------- renaming ----------
  function startRename(path) {
    if (!api.rename) return;
    const p = view?.panes().find((x) => x.find(path) !== null); if (!p) return;
    path = p.find(path); const e = p.rows[p.at.get(path)].entry; if (!e || edit?.path === path) return;
    // The letters that follow are meant for the name, not to pick another file by.
    if (renames.has(path)) { deaf = performance.now() + 1500; word.s = ""; api.busy?.(); return; }
    edit?.end(true); clearTimeout(slow);
    if (p.sel.set.size !== 1 || !p.sel.set.has(path) || c.active !== p) c.choose(p, only(path)); else p.reveal(p.at.get(path));
    const o = p.o, f = document.createElement(o.lines ? "textarea" : "input"), text = measure(o.type); f.className = "v-edit"; f.value = e.name; f.spellcheck = false; f.setAttribute("aria-label", "New name");
    const grow = () => {
      f.style.width = Math.min(edit.box.w, Math.max(36, Math.ceil(text(f.value)) + 14)) + "px";
      if (o.lines) { f.style.height = "0"; f.style.height = Math.min(82, f.scrollHeight + 2) + "px"; }
    };
    const before = f.value, mine = edit = {
      pane: p, path, el: f, box: null,
      place() { const i = p.at.get(path), b = this.box = o.nameBox(p.lay.rect(i), p.rows[i]); f.style.transform = `translate(${Math.round(b.x)}px,${Math.round(b.y)}px)${o.lines ? " translateX(-50%)" : ""}`; grow(); },
      end(save, focus) {
        if (edit !== this) return; edit = null;
        const name = f.value.replace(/[\r\n]+/g, " ").trim(); f.remove();
        if (save && f.value !== before && name && name !== e.name) send(p, e, name); else p.paint();
        if (focus) p.el.focus({ preventScroll: true });
      },
    };
    p.body.append(f); if (o.lines) f.rows = 1; edit.place(); p.paint(); f.focus({ preventScroll: true }); f.setSelectionRange(0, stemLength(e));
    f.addEventListener("input", grow);
    // Another window in front is not leaving the field: the text waits.
    f.addEventListener("blur", () => { if (document.hasFocus() || document.activeElement !== f) mine.end(true); });
    f.addEventListener("keydown", (k) => {
      k.stopPropagation(); if (k.isComposing) return;
      if (k.key === "Enter" || k.key === "Tab") { k.preventDefault(); mine.end(true, true); } else if (k.key === "Escape") { k.preventDefault(); mine.end(false, true); }
    });
    for (const n of ["pointerdown", "dblclick", "contextmenu"]) f.addEventListener(n, (k) => k.stopPropagation());
  }
  async function send(p, e, name) {
    const r = { name, path: null, done: false }; renames.set(e.path, r); p.again();
    try {
      const got = await api.rename(e, name); r.path = [got].flat()[0] ?? null; r.done = true;
      if (typeof r.path !== "string") r.path = null;
      if (!p.at.has(e.path)) renames.delete(e.path); else view?.fresh?.(p, e);
    } catch { if (renames.get(e.path) === r) renames.delete(e.path); p.again(); }
  }

  // ---------- mouse ----------
  const hitOf = (t) => {
    const p = t.closest?.(".v-pane")?.pane; if (!p) return null;
    const cell = t.closest(".v-cell"), hot = !!t.closest(".hot");
    return { p, cell, row: cell?.row?.entry && (!p.o.hot || hot) ? cell.row : null, name: !!t.closest(".v-name"), grab: hot };
  };
  const clear = (p) => { if (!p.o.across && (p.sel.set.size || c.active !== p)) c.choose(p, newSel(), false); };
  listen(root, "pointerdown", (e) => {
    if (e.button > 2) return;   // back and forward: the frame hears them, and nothing is chosen or left by them
    root.classList.remove("keys"); clearTimeout(slow); word.s = "";
    const t = e.target; if (t.closest("button, .v-grip")) return;
    const h = hitOf(t); if (!h) { if (t.closest(".v-ground") && c.active) { c.active.el.focus({ preventScroll: true }); e.preventDefault(); clear(c.active); } return; }
    const { p, row } = h, r = p.el.getBoundingClientRect();
    if (e.clientX - r.left > p.el.clientWidth || e.clientY - r.top > p.el.clientHeight) return;   // the scroll bar
    p.el.focus({ preventScroll: true }); e.preventDefault();
    if (e.button === 1) { if (row?.entry.is_dir) openAll([row.entry], { newTab: true }); return; }
    if (row && t.closest(".v-tri")) { if (!e.button) view.toggle(row.entry); return; }
    const mods = { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey }, had = row && p.sel.set.has(row.key);
    const wake = () => { if (c.active !== p) c.choose(p, p.sel, false); };
    if (e.button === 2) { if (!row) clear(p); else if (had) wake(); else c.choose(p, only(row.key), false); return; }
    if (e.button) return;
    const b = p.body.getBoundingClientRect(), bare = !mods.ctrl && !mods.shift; let base = p.sel.set;
    const twice = row && last?.key === row.key && e.timeStamp - last.t < 500, sole = had && p.sel.set.size === 1 && c.active === p;
    last = row ? { key: row.key, t: e.timeStamp, before: last?.key } : null;
    if (!row) { if (bare) { clear(p); base = new Set(); } } else if (!had || !bare) c.choose(p, pick(p.sel, p.rows, p.at, row.key, mods), false); else wake();
    press = { p, row, mods, base, id: e.pointerId, x: e.clientX, y: e.clientY, cx: e.clientX - b.left, cy: e.clientY - b.top, grab: h.grab || had, single: had && bare, rename: sole && h.name && !twice && bare && Date.now() - awake > 400 };
  });
  listen(window, "pointermove", (e) => {
    if (lasso) { lasso.x = e.clientX; lasso.y = e.clientY; return; }
    if (!press || Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4) return;
    const q = press; press = null;
    if (!(e.buttons & 1)) return;
    if (q.row && q.grab) { const list = chosen().map((x) => x.path); if (c.active === q.p && list.includes(q.row.key)) Promise.resolve(api.drag?.(list)).catch(() => {}); return; }
    if (q.p.o.across) return;
    const box = div("v-lasso"); q.p.body.append(box); try { root.setPointerCapture(q.id); } catch {}
    lasso = { ...q, box, x: e.clientX, y: e.clientY, key: null, rows: null, frame: requestAnimationFrame(tug) };
  });
  /** Scrolls a pane when the pointer is near its edge, faster further out. */
  const edge = (p, y) => { const r = p.el.getBoundingClientRect(), d = y < r.top + 24 ? y - r.top - 24 : y > r.bottom - 24 ? y - r.bottom + 24 : 0; if (d && !p.o.across) p.el.scrollTop += Math.sign(d) * Math.min(28, 2 + Math.abs(d) / 3); };
  function tug() {
    const q = lasso, p = q?.p; if (!q) return;
    cancelAnimationFrame(q.frame); q.frame = requestAnimationFrame(tug); edge(p, q.y);
    const b = p.body.getBoundingClientRect(), lim = (v, most) => Math.max(0, Math.min(most, v)), x = lim(q.x - b.left, p.w), y = lim(q.y - b.top, Math.max(p.h, p.lay.height));
    const l = Math.min(x, q.cx), t = Math.min(y, q.cy), w = Math.abs(x - q.cx), h = Math.abs(y - q.cy);
    q.box.style.cssText = `transform:translate(${l}px,${t}px);width:${w}px;height:${h}px`;
    const ids = p.lay.within(l, t, l + w, t + h, ...(p.o.hot ?? [0, 0])).filter((i) => p.rows[i].entry), k = ids.join();
    if (k === q.key && q.rows === p.rows) return;
    q.key = k; q.rows = p.rows;
    const keys = ids.map((i) => p.rows[i].key), base = new Set([...q.base].filter((k) => p.at.has(k)));
    c.choose(p, { set: lassoed(base, keys, q.mods), anchor: keys[0] ?? null, lead: keys.at(-1) ?? null }, false);
  }
  function endLasso() { const q = lasso; if (!q) return; lasso = null; cancelAnimationFrame(q.frame); q.box.remove(); try { root.releasePointerCapture(q.id); } catch {} }
  listen(window, "pointerup", (e) => {
    if (lasso) { tug(); const p = lasso.p; endLasso(); view.chosen?.(p); return; }
    const q = press; press = null; if (!q?.row || e.button) return;
    const sel = () => q.p.sel;
    if (q.single && sel().set.size > 1 && q.p.at.has(q.row.key)) c.choose(q.p, only(q.row.key), false);
    if (q.rename) slow = setTimeout(() => { if (sel().set.size === 1 && sel().set.has(q.row.key) && document.hasFocus()) startRename(q.row.key); }, 520);
  });
  listen(window, "pointercancel", () => { press = null; endLasso(); });
  listen(root, "dragstart", (e) => e.preventDefault());
  listen(root, "dblclick", (e) => {
    clearTimeout(slow); const h = hitOf(e.target); if (!h?.row || last?.key !== h.row.key || last.before !== last.key || e.target.closest(".v-tri") || view.stays?.(h.row.entry)) return;
    openAll([h.row.entry], e.ctrlKey ? { newTab: true } : {});
  });
  listen(root, "contextmenu", (e) => {
    e.preventDefault(); clearTimeout(slow); press = null;
    let x = e.clientX, y = e.clientY;
    if (e.button !== 2) { const p = c.active, r = (p?.cells.get(p.sel.lead) ?? p?.el ?? root).getBoundingClientRect(); x = r.left + Math.min(r.width / 2, 120); y = r.top + Math.min(r.height / 2, 60); }   // the menu key
    api.menu?.(chosen(), x, y);
  });

  // ---------- things dragged over us ----------
  /** What is dragged and where, as last heard. The ring is worked out again for every picture: rows move under a still pointer. */
  let over = null, frame = 0;
  /** key: the row with the blue ring, null for the ground of the pane, undefined for nothing. */
  const aim = (d) => { const old = drop; drop = d; clearTimeout(old?.timer); old?.pane.paint(); d?.pane.paint(); api.aimed?.(); };
  const target = ({ x, y, paths = [], copy }) => {
    const t = document.elementFromPoint(x, y); if (!t || !root.contains(t)) return null;
    const h = hitOf(t), p = h?.p ?? view.panes().at(-1), e = h?.row?.entry;
    if (e?.is_dir && mayDrop(paths, e.path, copy)) return { pane: p, key: e.path, path: e.path, entry: e, tri: !!t.closest(".v-tri"), y };
    const into = h?.cell?.row?.parent ?? null, shown = into ?? p.o.path?.() ?? c.folder.path, first = shown === c.folder.path, path = first ? diskOf(c.folder) ?? shown : shown;
    return !e?.is_dir && mayDrop(paths, path, copy) && (!first || c.folder.writable) ? { pane: p, key: into, path, y } : { pane: p, key: undefined, path: null, y };
  };
  listen(host, "finder-drop", (e) => {
    const d = e.detail; if (!view) return;
    if (d.kind === "over") { over = d; follow(); frame ||= requestAnimationFrame(glide); return; }
    over = null; aim(null);   // what is let go the frame puts where the ring was
  });
  function follow() {
    const t = target(over);
    if (drop && t && drop.pane === t.pane && drop.key === t.key && drop.path === t.path) drop.tri = t.tri; else if (drop || t) aim(t);
    waitOn(drop);
  }
  /** A folder that files rest on opens. `still`: another one has just opened under a resting mouse; the next one waits until the mouse moves. */
  function waitOn(t) { if (t?.entry && !t.timer && !over.still) t.timer = setTimeout(() => { api.springs?.(); if (!view.spring?.(t.entry, t.tri)) { aim(null); openAll([t.entry]); } }, 700); }
  function glide() { frame = 0; if (!over || !view) return; if (drop) edge(drop.pane, over.y); follow(); frame = requestAnimationFrame(glide); }

  // ---------- keys ----------
  const step = (p, i, dx, dy) => {
    if (dy && p.lay.g.cols > 1 && !p.o.across) { for (let at = i, to; (to = p.lay.line(at, dy)) !== at; at = to) if (may(p.rows[to])) return to; return i; }
    const way = dx || dy, n = p.rows.length; let k = i;
    do k += way; while (k >= 0 && k < n && !may(p.rows[k]));
    return k < 0 || k >= n ? i : k;
  };
  const go = (p, i, shift) => { const k = p.rows[i]?.key; if (k != null) c.choose(p, shift && p.sel.lead ? pick({ ...p.sel, anchor: p.sel.anchor ?? p.sel.lead }, p.rows, p.at, k, { shift }) : only(k)); };
  const WAYS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  /** All of the pane the person is in: in columns only that column. */
  function selectAll() { const p = c.active, all = p ? p.rows.filter((r) => r.entry).map((r) => r.key) : []; if (all.length) c.choose(p, { set: new Set(all), anchor: all[0], lead: p.sel.lead ?? all[0] }, false); }
  function key(e) {
    // What is typed in a field, ours or the search, is not for the files.
    if (!view || e.target?.closest?.("input, textarea, select")) return false;
    const graph = e.getModifierState?.("AltGraph"), ctrl = (e.ctrlKey || e.metaKey) && !graph, k = e.key, p = c.active ?? view.panes()[0], list = chosen();
    const used = () => { root.classList.add("keys"); clearTimeout(slow); return true; };
    if (e.altKey && !graph) return false;
    if (ctrl) {
      const l = k.toLowerCase(); word.s = ""; if (e.shiftKey) return false;
      if (l === "a") { selectAll(); return used(); }
      if ((l === "o" || k === "ArrowDown") && list.length) { if (!e.repeat) openAll(list); return used(); }
      return false;
    }
    if (k === "Escape") { if (!lasso) return false; const q = lasso; endLasso(); c.choose(q.p, { set: q.base, anchor: null, lead: null }, false); return used(); }
    if (k === "Enter" || k === "F2") { if (list.length !== 1) return false; used(); if (!e.repeat) startRename(list[0].path); return true; }
    if (k === " " && !(word.s && e.timeStamp - word.t < 600)) { if (!list.length) return false; if (!e.repeat) api.quicklook?.(list.find((x) => x.path === p.sel.lead) ?? list[0]); return used(); }
    const way = WAYS[k], n = p.rows.length, page = k === "PageUp" ? -1 : k === "PageDown" ? 1 : 0;
    if (way || page || k === "Home" || k === "End") {
      word.s = "";
      if (way?.[0] && view.side && (e.shiftKey || view.side(way[0], p))) return used();
      if (!n) return used();
      const at = p.at.get(p.sel.lead), first = step(p, -1, 1, 0), end = step(p, n, -1, 0); let to = at;
      if (k === "Home") to = first; else if (k === "End") to = end;
      else if (at === undefined) to = way && way[0] + way[1] < 0 ? end : first;
      else if (way) to = step(p, at, ...way);
      else for (let i = Math.max(1, Math.floor((p.o.across ? p.w / p.lay.g.pitch : p.h / p.lay.g.rowH) - 1)); i > 0; i--) to = p.o.across ? step(p, to, page, 0) : step(p, to, 0, page);
      go(p, to, e.shiftKey); return used();
    }
    if ([...k].length !== 1) return false;
    word = { s: e.timeStamp - word.t < 1000 ? word.s + k : k, t: e.timeStamp };
    const i = typed(api.may ? p.rows.map((r) => may(r) ? r : { key: r.key }) : p.rows, word.s); if (i >= 0) go(p, i, false);
    return used();
  }

  /** Somebody asked for a second name while the first one was still being written, was refused, and types it all the same: none of
      these keys may reach the files, or Delete puts one in the bin. Over after a pause, with Enter or Escape, and with the mouse. */
  const blind = (e) => {
    if (performance.now() >= deaf) return false;
    if (e.key === "Enter" || e.key === "Escape") { deaf = 0; return true; }
    const text = !e.altKey && (e.ctrlKey ? /^([acvxyz]|Backspace|Delete|Arrow(Left|Right))$/i : /^(.|Backspace|Delete|Home|End|Arrow(Left|Right|Up|Down))$/u).test(e.key);
    if (text) deaf = performance.now() + 1500;
    return text;
  };
  listen(document, "pointerdown", () => { deaf = 0; }, { capture: true });

  // ---------- grey while somebody else has the keys ----------
  const away = () => { const a = document.activeElement; root.classList.toggle("away", !document.hasFocus() || !root.contains(a) && !!a?.closest?.("input, textarea")); };
  const everything = () => { for (const p of view?.panes() ?? []) p.again(); view?.redo?.(); facts(undefined, true); };
  listen(document, "keydown", (e) => { if (e.key === "Tab") root.classList.add("keys"); }, { capture: true });   // the ring of who came by Tab
  listen(document, "focusin", away); listen(document, "focusout", () => queueMicrotask(away));
  listen(window, "blur", () => { away(); press = null; clearTimeout(slow); });
  listen(window, "focus", () => {
    awake = Date.now(); away(); edit?.el.focus({ preventScroll: true });
    const day = new Date().toDateString(); if (day !== today) { today = day; if (view) view.show(true, true); }   // "Today" is another day now
  });
  listen(document.fonts, "loadingdone", () => { wide.clear(); cuts.clear(); face = ""; everything(); });

  // ---------- from outside ----------
  const views = {
    blind,
    show(folder, opts = {}) {
      const old = c.opts, next = { ...old }; for (const k of ["view", "sort", "group", "size", "h24", "found", "preview", "about", "paneW"]) if (opts[k] !== undefined) next[k] = opts[k];
      if (!VIEWS[next.view]) next.view = "icons";
      const keep = !!opts.keep && !!c.folder && same(folder.path, c.folder.path), other = !view || next.view !== old.view, was = keep ? chosen().map((e) => e.path) : [];
      const order = JSON.stringify([old.sort, old.group]) === JSON.stringify([next.sort, next.group]);
      if (!keep || other) { edit?.end(true); endLasso(); press = null; clearTimeout(slow); word.s = ""; aim(null); }
      if (!keep) { over = null; renames.clear(); c.pics.again(); c.large.again(); next.found = !!opts.found; }
      c.folder = folder; c.opts = next;
      if (other) { view?.stop(); c.active = null; root.dataset.view = next.view; }
      beside();
      if (other) view = VIEWS[next.view](c);
      view.show(keep && !other, order, opts.removed ?? []);
      if (opts.select?.length) selectPaths(opts.select); else if (other && was.length) selectPaths(was);
      view.ready?.(!keep || other); tell(); away();
    },
    select(paths, { scroll = true } = {}) { if (view) { selectPaths(paths, scroll); view.ready?.(false); } },
    selected: chosen, selectAll, startRename, key, aimed: () => drop?.path ?? null,
    setView(name) { if (!VIEWS[name] || name === c.opts.view) return; if (c.folder) views.show(c.folder, { view: name, keep: true }); else c.opts.view = name; },
    setSize(px) {
      const to = Math.max(32, Math.min(128, Math.round(px))); if (to === c.opts.size) return; c.opts.size = to; if (c.opts.view !== "icons") return;
      clearTimeout(sizing); sizing = setTimeout(() => { sizing = 0; everything(); }, 180); everything();
    },
    /** Tags have changed. */
    tagged: () => everything(),
    focus() { (c.active ?? view?.panes()[0])?.el.focus({ preventScroll: true }); },
    stop() { off.abort(); clearTimeout(slow); clearTimeout(sizing); edit?.end(false); endLasso(); over = null; aim(null); view?.stop(); view = null; side?.stop(); c.pics.stop(); c.large.stop(); root.remove(); },
  };
  return views;
}

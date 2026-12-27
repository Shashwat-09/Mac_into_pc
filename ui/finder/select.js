// The rules of the views without any drawing: order, groups, places, names, dates, selection. All of it can be tested alone.
const co = new Intl.Collator("en", { numeric: true, sensitivity: "base" });

const plain = (a, b) => a < b ? -1 : a > b ? 1 : 0;
export const compareNames = (a, b) => co.compare(a, b) || plain(a, b);
const byName = (a, b) => compareNames(a.name, b.name) || plain(a.path, b.path);

/** Folders stand among the files, as on the Mac. The same value: by name, always from A. */
export function sortEntries(items, { by = "name", down = false } = {}) {
  const v = { size: (e) => e.size ?? -1, modified: (e) => e.modified, created: (e) => e.created }[by], way = down ? -1 : 1;
  return [...items].sort(v ? (a, b) => way * (v(a) - v(b)) || byName(a, b) : by === "kind" ? (a, b) => way * co.compare(a.type_name, b.type_name) || byName(a, b) : (a, b) => way * byName(a, b));
}

const KINDS = ["Folders", "Applications", "Documents", "PDF Documents", "Images", "Movies", "Music", "Other"];
export const kindGroup = (e) => e.is_dir ? "Folders" : /\.(exe|msi|lnk|appref-ms|bat|cmd)$/i.test(e.path) ? "Applications"
  : { image: "Images", video: "Movies", audio: "Music", pdf: "PDF Documents", text: "Documents" }[e.kind] ?? (/\.(docx?|xlsx?|pptx?|odt|ods|odp|rtf|pages|numbers|key)$/i.test(e.path) ? "Documents" : "Other");
const days = (t, now) => { const a = new Date(t * 1000), b = new Date(now * 1000); return Math.round((Date.UTC(b.getFullYear(), b.getMonth(), b.getDate()) - Date.UTC(a.getFullYear(), a.getMonth(), a.getDate())) / 864e5); };
export function dateGroup(t, now) {
  if (!t) return "No Date";
  const n = days(t, now), d = new Date(t * 1000);
  return n <= 0 ? "Today" : n === 1 ? "Yesterday" : n <= 7 ? "Previous 7 Days" : n <= 30 ? "Previous 30 Days"
    : d.getFullYear() === new Date(now * 1000).getFullYear() ? d.toLocaleDateString("en", { month: "long" }) : String(d.getFullYear());
}
/** Sorted entries as [{ name, items }]: by date when they are sorted by one, else by kind. */
export function groupEntries(sorted, sort, now) {
  const date = sort.by === "modified" || sort.by === "created", m = new Map();
  for (const e of sorted) { const g = date ? dateGroup(e[sort.by], now) : kindGroup(e); m.get(g)?.push(e) ?? m.set(g, [e]); }
  const out = [...m].map(([name, items]) => ({ name, items }));
  return date ? out : out.sort((a, b) => KINDS.indexOf(a.name) - KINDS.indexOf(b.name));
}

// ---------- words ----------
/** `long`: the month in full, "day": with the day of the week. */
export function dateWords(t, now, h24 = false, long = false) {
  if (!t) return "--";
  const d = new Date(t * 1000), n = days(t, now);
  const at = d.toLocaleTimeString("en-US", { hour: h24 ? "2-digit" : "numeric", minute: "2-digit", hourCycle: h24 ? "h23" : "h12" }).replace(/\u202f/g, " ");
  return (n === 0 ? "Today" : n === 1 ? "Yesterday" : `${d.toLocaleDateString("en-US", { month: long ? "long" : "short", ...(long === "day" ? { weekday: "long" } : {}), day: "numeric", year: "numeric" })}`) + " at " + at;
}
export function sizeWords(n) {
  if (n == null) return "--";
  if (n < 1000) return n === 0 ? "Zero bytes" : n === 1 ? "1 byte" : n + " bytes";
  let u = 0; n /= 1000;
  while (u < 3 && n >= (u ? 999.95 : 999.5)) { n /= 1000; u++; }
  return +n.toFixed(Math.min(u, 2)) + " " + ["KB", "MB", "GB", "TB"][u];
}

// ---------- names ----------
const seg = new Intl.Segmenter("en"), letters = (s) => /^[ -~]*$/.test(s) ? s : Array.from(seg.segment(s), (x) => x.segment);
const text = (a) => typeof a === "string" ? a : a.join("");
/** The largest n for which fits(n) holds; fits(0) is taken for granted. */
const most = (hi, fits) => { let lo = 0; while (lo < hi) { const m = (lo + hi + 1) >> 1; fits(m) ? lo = m : hi = m - 1; } return lo; };
/** Where the ending begins (".pdf"), or the end of a name without one. */
const ending = (a) => { const s = text(a), dot = s.lastIndexOf("."), e = s.slice(dot); return dot < 1 || e.length < 2 || e.length > 10 || /[^\w.-]/.test(e) ? a.length : a.length - e.length; };
export function cutMiddle(name, width, measure) {
  if (measure(name) <= width) return name;
  const a = letters(name), end = a.length - ending(a), make = (n) => { const tail = Math.max(Math.floor(n / 2), Math.min(end, n - 1)); return text(a.slice(0, n - tail)).trimEnd() + "\u2026" + text(a.slice(a.length - tail)).trimStart(); };
  return make(most(a.length - 1, (n) => measure(make(n)) <= width));
}
/** Two lines at most; the second is cut in its middle. */
export function nameLines(name, width, measure) {
  if (measure(name) <= width) return [name];
  const a = letters(name), n = Math.max(1, most(a.length, (k) => measure(text(a.slice(0, k)).trimEnd()) <= width));
  let at = n;
  if (a[n] !== " ") for (let i = n; i > 0; i--) if (a[i - 1] === " " || a[i - 1] === "-") { at = i; break; }
  at = Math.min(at, ending(a));
  return [text(a.slice(0, at)).trimEnd(), cutMiddle(text(a.slice(at)).trimStart(), width, measure)];
}
/** How many letters a rename chooses: all before the ending, all of a folder or of a name whose ending Windows hides. */
export const stemLength = (e) => { const dot = e.name.lastIndexOf("."); return e.is_dir || dot < 1 || !e.path.toLowerCase().endsWith(e.name.toLowerCase()) ? e.name.length : dot; };

// ---------- places ----------
/** blocks: [{ name|null, from, to }] over one flat row of entries. g: { cols, x, y, pitch, rowH, headH, gap, end }. Every view is this with other numbers. */
export function gridLayout(blocks, g) {
  let y = g.y ?? 0;
  const bs = blocks.filter((b) => b.to > b.from).map((b) => {
    const top = y + (b.name != null ? g.headH : 0), rows = Math.ceil((b.to - b.from) / g.cols), r = { ...b, y, top, rows, bottom: top + rows * g.rowH };
    y = r.bottom + (b.name != null ? g.gap ?? 0 : 0);
    return r;
  });
  const of = (i) => bs.find((b) => i < b.to), count = bs.at(-1)?.to ?? 0;
  return {
    blocks: bs, count, g, height: y + (g.end ?? 0), width: g.x * 2 + g.cols * g.pitch,
    rect(i) { const b = of(i), n = i - b.from; return { x: g.x + n % g.cols * g.pitch, y: b.top + Math.floor(n / g.cols) * g.rowH, w: g.pitch, h: g.rowH }; },
    /** All that touch the box; ix and iy are empty edges of a cell that do not count. */
    within(x1, y1, x2, y2, ix = 0, iy = 0) {
      const out = [], c1 = Math.max(0, Math.floor((x1 - g.x + ix) / g.pitch)), c2 = Math.min(g.cols, Math.ceil((x2 - g.x - ix) / g.pitch)) - 1;
      if (c2 < c1) return out;
      for (const b of bs) {
        if (b.bottom < y1 || b.top > y2) continue;
        const r1 = Math.max(0, Math.floor((y1 - b.top + iy) / g.rowH)), r2 = Math.min(b.rows, Math.ceil((y2 - b.top - iy) / g.rowH)) - 1;
        for (let r = r1; r <= r2; r++) for (let c = c1, i = b.from + r * g.cols + c1; c <= c2 && i < b.to; c++, i++) out.push(i);
      }
      return out;
    },
    /** One line up or down in the same column, over the heads as well. */
    line(i, way) {
      let at = bs.indexOf(of(i)), b = bs[at]; const c = (i - b.from) % g.cols; let r = Math.floor((i - b.from) / g.cols) + way;
      if (r < 0) { b = bs[--at]; if (!b) return i; r = b.rows - 1; } else if (r >= b.rows) { b = bs[++at]; if (!b) return i; r = 0; }
      return Math.min(b.from + r * g.cols + c, b.to - 1);
    },
  };
}

// ---------- selection: { set, anchor, lead } of paths; rows: [{ key, entry }], at: Map key -> index ----------
export const newSel = () => ({ set: new Set(), anchor: null, lead: null });
export function pick(sel, rows, at, path, { ctrl = false, shift = false } = {}) {
  const from = shift && at.has(sel.anchor) ? sel.anchor : null;
  if (from !== null) {
    const a = at.get(from), b = at.get(path), set = ctrl ? new Set(sel.set) : new Set();
    for (let i = Math.min(a, b); i <= Math.max(a, b); i++) if (rows[i].entry) set.add(rows[i].key);
    return { set, anchor: from, lead: path };
  }
  if (ctrl) { const set = new Set(sel.set); set.has(path) ? set.delete(path) : set.add(path); return { set, anchor: path, lead: path }; }
  return { set: new Set([path]), anchor: path, lead: path };
}
/** What a lasso chooses: Shift adds, Ctrl turns over, else only what it touches. */
export function lassoed(base, touched, { ctrl = false, shift = false } = {}) {
  if (!ctrl && !shift) return new Set(touched);
  const set = new Set(base);
  for (const k of touched) ctrl && base.has(k) ? set.delete(k) : set.add(k);
  return set;
}
const fold = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
/** The row a typed text means: the first that begins with it, else the next one in the alphabet. */
export function typed(rows, s) {
  const f = fold(s); let next = -1;
  for (let i = 0; i < rows.length; i++) {
    const n = rows[i].entry?.name; if (n == null) continue;
    if (fold(n.slice(0, s.length * 2 + 2)).startsWith(f)) return i;
    if (co.compare(n, s) > 0 && (next < 0 || co.compare(n, rows[next].entry.name) < 0)) next = i;
  }
  return next;
}
export const parentOf = (p) => { const i = p.replace(/\\+$/, "").lastIndexOf("\\"); return i < 0 ? "" : i === 2 ? p.slice(0, 3) : p.slice(0, i); };
export const same = (a, b) => a != null && b != null && a.replace(/\\+$/, "").toLowerCase() === b.replace(/\\+$/, "").toLowerCase();
/** The folder of the disk behind a list of files. Shared is one with another name, the other lists of ours are none. */
export const SHARED = "mac_into_pc:shared";
export const diskOf = (f) => !f.path.startsWith("mac_into_pc:") ? f.path : f.path === SHARED && f.items?.length ? parentOf(f.items[0].path) : null;
/** May these go there? Not into themselves, and moving to where they are is nothing. */
export const mayDrop = (paths, to, copy) => paths.length > 0 && !paths.some((p) => same(p, to) || to.toLowerCase().startsWith(p.replace(/\\+$/, "").toLowerCase() + "\\")) && (copy || !paths.every((p) => same(parentOf(p), to)));

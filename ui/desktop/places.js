// Where the icons of the desktop stand, without any drawing: all of it can be tested alone.
// A spot is { col, row }: column from the right edge, row from the top. No two icons ever share one.
// Under a widget no icon stands (`g.blocked`): it steps aside while its own place stays saved, and comes back when the widget goes.
import { sortEntries } from "../finder/select.js";

export const key = (p) => p.toLowerCase();
export const SORTS = { none: "None", name: "Name", kind: "Kind", modified: "Date Modified", created: "Date Created", size: "Size" };
// As on the Mac: with icons of 64 a place is 124 wide and 112 high.
const SIDE = 5, HEAD = 5, WIDE = 60, HIGH = 48, FLAT = 32, TWO_LINES = 44, LEAST = 32;

/** The places on a screen of w x h css px: `cell` wide and `high`. When some of `n` would find none, the icons get smaller, then
 *  smaller still with the name on one line. `more`: even that is not enough, and the last place belongs to the tile "N more".
 *  `rects`: what the widgets cover, { x, y, w, h } in css px; `blocked` in the answer has the numbers of the places under them. */
export function grid({ w, h, top = 0, bottom = 0, icon = 64, rects = [] }, n = 0) {
  const make = (icon, lines) => { const cell = icon + WIDE, high = icon + (lines > 1 ? HIGH : FLAT); return under({ icon, cell, high, lines, right: w - SIDE, top: top + HEAD, cols: Math.max(1, Math.floor((w - 2 * SIDE) / cell)), rows: Math.max(1, Math.floor((h - top - bottom - HEAD) / high)) }, rects); };
  const holds = (g) => g.cols * g.rows - (g.blocked?.size ?? 0) >= n;
  let g = make(icon, 2);
  for (let s = icon - 4; !holds(g) && s >= TWO_LINES; s -= 4) g = make(s, 2);
  for (let s = Math.min(icon, TWO_LINES + 4); !holds(g) && s >= LEAST; s -= 4) g = make(s, 1);
  return { ...g, more: !holds(g) };
}
export const rectOf = (g, { col, row }) => ({ x: g.right - (col + 1) * g.cell, y: g.top + row * g.high, w: g.cell, h: g.high });
const number = (g, s) => s.col * g.rows + s.row, spotOf = (g, i) => ({ col: Math.floor(i / g.rows), row: i % g.rows });
function under(g, rects) {
  if (!rects.length) return g; const blocked = new Set();
  for (let i = 0; i < g.cols * g.rows; i++) { const c = rectOf(g, spotOf(g, i)); if (rects.some((r) => c.x < r.x + r.w && r.x < c.x + c.w && c.y < r.y + r.h && r.y < c.y + c.h)) blocked.add(i); }
  return { ...g, blocked };
}
/** Whether a widget lies there. `g.blocked`: a Set of numbers of places, or a function of the spot. */
const isBlocked = (g, s) => typeof g.blocked === "function" ? !!g.blocked(s) : !!g.blocked?.has(number(g, s));
/** Where the tile "N more" stands: the last place that no widget covers. */
export function lastSpot(g) { for (let i = g.cols * g.rows - 1; i >= 0; i--) if (!isBlocked(g, spotOf(g, i))) return spotOf(g, i); return { col: g.cols - 1, row: g.rows - 1 }; }
const inside = (g, s) => s.col >= 0 && s.row >= 0 && s.col < g.cols && s.row < g.rows;
const into = (g, s) => ({ col: Math.max(0, Math.min(g.cols - 1, s.col)), row: Math.max(0, Math.min(g.rows - 1, s.row)) });
/** The place under a point of the screen, or the nearest one beside a widget that lies there. */
export function spotAt(g, x, y) {
  const s = into(g, { col: Math.floor((g.right - x) / g.cell), row: Math.floor((y - g.top) / g.high) }); if (!isBlocked(g, s)) return s;
  const n = seats(g, false); return n.left ? n.near(s) : s;
}
const room = (g) => seats(g).left;
/** Whether one more finds a place. */
export const hasRoom = (place, g) => room(g) > place.size;
/** The same rows and columns; the widgets may be others. */
export const sameRows = (a, b) => !!a && ["cols", "rows", "cell", "high", "icon", "lines", "right", "top"].every((k) => a[k] === b[k]);
/** The same places for icons: nothing that anybody would see has changed. */
export const sameGrid = (a, b) => sameRows(a, b) && a.more === b.more && (a.blocked?.size ?? 0) === (b.blocked?.size ?? 0) && [...(a.blocked ?? [])].every((i) => b.blocked.has(i));

/** Who sits where. Taken from the start: what lies under a widget, and the place of the tile. */
function seats(g, tile = g.more) {
  const spot = (i) => spotOf(g, i), at = (s) => number(g, s), n = Array.from({ length: g.cols * g.rows }, (_, i) => isBlocked(g, spot(i)));
  if (tile) n[at(lastSpot(g))] = true;
  const take = (s) => { n[at(s)] = true; return { col: s.col, row: s.row }; };
  return {
    left: n.filter((t) => !t).length, take, free: (s) => inside(g, s) && n[at(s)] === false,
    /** From the upper right corner downwards, then to the left. */
    next: () => take(spot(n.indexOf(false))),
    near(want) {
      const w = into(g, want); let best = 0, far = Infinity;
      n.forEach((taken, i) => { const s = spot(i), d = (s.col - w.col) ** 2 + (s.row - w.row) ** 2; if (!taken && d < far) { far = d; best = i; } });
      return take(spot(best));
    },
  };
}

/** Gives the items their places: { place: Map path -> spot, fresh: paths that had none, more: paths that find no room }.
 *  `spots`: Map key -> { col, row }, as saved. Those of Windows itself (`system`) come first.
 *  Sorted: one after the other. Else everything stands where it was; what lies outside of this screen or under a widget comes to the
 *  nearest free place, and its old one stays saved until there is room again; new files get the next free place, or one near `near`.
 *  `must`: paths that have to show even when the room is short, for what the person has just made or moved; the last one first.
 *  `stay`: Map path -> spot, where they show now. When only the files have changed nobody else moves, also not one that stands away from its own place,
 *  and when the room is short these go on showing.
 *  `keep`: the same, when only the widgets are others: who can go home does, and who cannot stays where it is if nothing lies there now. */
export function arrange(items, spots, g, { sort = "none", near = null, must = new Set(), stay = null, keep = null } = {}) {
  // One place saved for two: the one that was put there last stands there.
  const turn = new Map([...spots.keys()].map((k, i) => [k, i])), late = (e) => turn.get(key(e.path));
  const place = new Map(), s = seats(g), fresh = [], old = (e) => spots.get(key(e.path)), own = items.filter((e) => e.system), files = items.filter((e) => !e.system);
  const list = sort !== "none" ? sortEntries(files, { by: sort, down: ["modified", "created", "size"].includes(sort) })
    : [...files.filter(old).sort((a, b) => old(a).col - old(b).col || old(a).row - old(b).row || late(b) - late(a)), ...sortEntries(files.filter((e) => !old(e)))];
  const by = new Map(list.map((e) => [e.path, e])), all = [...new Set([...own, ...[...must].reverse().map((p) => by.get(p)).filter(Boolean), ...(stay && sort === "none" ? list.filter((e) => stay.has(e.path)) : []), ...list])], has = room(g), shows = new Set(all.slice(0, has)), more = all.slice(has).map((e) => e.path);
  const here = [...own, ...list].filter((e) => shows.has(e));
  if (sort !== "none") { for (const e of here) place.set(e.path, s.next()); return { place, fresh, more }; }
  const later = [], fresher = [];
  if (stay) for (const e of here) { const at = stay.get(e.path); if (at && old(e) && s.free(at)) place.set(e.path, s.take(at)); }
  for (const e of here) { if (place.has(e.path)) continue; const o = old(e); if (!o) fresher.push(e); else if (s.free(o)) place.set(e.path, s.take(o)); else later.push([e, o]); }
  const away = later.filter(([e]) => { const at = keep?.get(e.path); if (!at || !s.free(at)) return true; place.set(e.path, s.take(at)); return false; });
  for (const [e, o] of away) place.set(e.path, s.near(o));
  for (const e of fresher) { place.set(e.path, near && !e.system ? s.near(near) : s.next()); fresh.push(e.path); }
  return { place, fresh, more };
}
/** From the upper right downwards, then to the left. */
export const inOrder = (place) => [...place.keys()].sort((a, b) => { const p = place.get(a), q = place.get(b); return p.col - q.col || p.row - q.row; });
/** These go somewhere else: `to(spot, index)` says where to, the nearest free place counts. Map path -> spot.
 *  `swap`: they get the very places they are dropped on, and who stood there takes the nearest one that they left; it is in the answer too. */
export function move(place, paths, g, to, swap = false) {
  const s = seats(g), go = new Set(paths), out = new Map(), others = [...place].filter(([p]) => !go.has(p)).map(([p, spot]) => [p, into(g, spot)]);
  // First those whose own new place is free: one that comes over a widget must not push the next one off.
  const land = () => { const l = inOrder(place).filter((p) => go.has(p)).map((p, i) => [p, to(place.get(p), i)]), rest = l.filter(([p, w]) => s.free(w) ? (out.set(p, s.take(w)), false) : true); for (const [p, w] of rest) out.set(p, s.near(w)); };
  if (!swap) { for (const [, spot] of others) s.take(spot); land(); return out; }
  land();
  const aside = others.filter(([, spot]) => !s.free(spot) || !s.take(spot)), left = inOrder(place).filter((p) => go.has(p)).map((p) => into(g, place.get(p)));
  const far = (a, b) => (a.col - b.col) ** 2 + (a.row - b.row) ** 2;
  for (const [p, spot] of aside) { const own = left.filter((l) => s.free(l)).sort((a, b) => far(a, spot) - far(b, spot))[0]; out.set(p, own ? s.take(own) : s.near(spot)); }
  return out;
}
/** How far these can go together before the first of them meets the edge: a group keeps its shape. */
export function reach(place, paths, g, cols, rows) {
  const all = paths.map((p) => place.get(p)).filter(Boolean), hold = (n, l, end) => Math.max(-Math.min(...l), Math.min(end - 1 - Math.max(...l), n)) || 0;
  return all.length ? [hold(cols, all.map((s) => s.col), g.cols), hold(rows, all.map((s) => s.row), g.rows)] : [0, 0];
}
/** No gaps any more, in the order they stand. */
export function cleanUp(place, g) { const s = seats(g); return new Map(inOrder(place).map((p) => [p, s.next()])); }

/** The neighbour in a direction, or null: straight ahead counts more than aside. */
export function step(place, from, dir) {
  const a = place.get(from); if (!a) return inOrder(place)[0] ?? null;
  let best = null, far = Infinity;
  for (const [p, b] of place) {
    const x = a.col - b.col, y = b.row - a.row, [ahead, aside] = { ArrowLeft: [-x, y], ArrowRight: [x, y], ArrowUp: [-y, x], ArrowDown: [y, x] }[dir];
    if (ahead > 0 && ahead + 3 * Math.abs(aside) < far) { far = ahead + 3 * Math.abs(aside); best = p; }
  }
  return best;
}
/** All whose icon or name a box touches. */
export const touched = (place, g, x1, y1, x2, y2) => [...place].filter(([, s]) => { const r = rectOf(g, s), i = (g.cell - g.icon) / 2; return r.x + i < x2 && r.x + r.w - i > x1 && r.y + 2 < y2 && r.y + r.h - (g.lines > 1 ? 14 : 2) > y1; }).map(([p]) => p);

// ---------- names ----------
/** The ending in a name, with its dot. "Version 1.2" and "St. John" have none. */
const ending = (name) => /.(\.(?=[a-z0-9]*[a-z])[a-z0-9]{1,12})$/i.exec(name)?.[1] ?? "";
const fileName = (e) => e.path.split("\\").pop();
/** What the desktop leaves out: the ending of a shortcut and of an app. Not of "Invoice.pdf.exe", which would pass for a document. */
const unsaid = (e) => { if (e.is_dir) return ""; const x = /.(\.(?:lnk|url|pif|appref-ms|exe))$/i.exec(fileName(e))?.[1] ?? ""; return /^\.exe$/i.test(x) && ending(fileName(e).slice(0, -x.length)) ? "" : x; };
/** The name as the desktop shows it, with its ending as on the Mac, also where Windows hides endings. */
export const shownName = (e) => e.is_dir ? e.name : fileName(e).slice(0, fileName(e).length - unsaid(e).length);
/** How many letters of the shown name a rename chooses: all before the ending. */
export const stemLength = (e) => shownName(e).length - (e.is_dir ? 0 : ending(shownName(e)).length);
/** The whole new name for what was typed. An ending that was not shown, or not typed, stays. */
export const wholeName = (e, typed) => {
  if (e.is_dir) return typed;
  const x = unsaid(e); if (x) return typed.toLowerCase().endsWith(x.toLowerCase()) ? typed : typed + x;
  return ending(typed) ? typed : typed + ending(fileName(e));
};

/** What is saved: all that are there, and the last 300 that are not: they may come back with Undo. */
export function toSave(spots, items) {
  const here = new Set(items.map((e) => key(e.path))), all = [...spots.values()];
  return [...all.filter((s) => !here.has(key(s.path))).slice(-300), ...all.filter((s) => here.has(key(s.path)))].map(({ path, col, row }) => ({ path, col, row }));
}

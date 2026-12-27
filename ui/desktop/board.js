// Where the widgets of the desktop stand, without any drawing: all of it can be tested alone.
// The board has units of 90 css px from the upper left corner; a card is 16 smaller than the units it covers. No two ever overlap.
export const UNIT = 90, GAP = 16, EDGE = 16, HEAD = 14;
const UNITS = { s: [2, 2], m: [4, 2], l: [4, 4] };
export const units = (size) => UNITS[size] ?? UNITS.s;

/** The units a screen of w x h css px has room for, between the menu bar (`top`) and the dock (`bottom`). */
export const board = ({ w, h, top = 0, bottom = 0 }) => ({ cols: Math.max(0, Math.floor((w - EDGE) / UNIT)), rows: Math.max(0, Math.floor((h - bottom - top - HEAD + GAP) / UNIT)), x0: EDGE, y0: top + HEAD });
/** The card of an item { size, x, y } in css px. */
export const rectOf = (b, { size, x, y }) => { const [c, r] = units(size); return { x: b.x0 + x * UNIT, y: b.y0 + y * UNIT, w: c * UNIT - GAP, h: r * UNIT - GAP }; };
export const fits = (b, { size, x, y }) => { const [c, r] = units(size); return Number.isInteger(x) && Number.isInteger(y) && x >= 0 && y >= 0 && x + c <= b.cols && y + r <= b.rows; };
const over = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
/** Gadgets of other programs come as [x, y, w, h]. */
const plain = (others) => (others ?? []).map((o) => Array.isArray(o) ? { x: o[0], y: o[1], w: o[2], h: o[3] } : o);
const open = (b, it, taken) => { if (!fits(b, it)) return false; const r = rectOf(b, it); return !taken.some((t) => over(r, t)); };
/** The free place nearest to a point of the screen, for the upper left corner of the card. Null: there is none. */
function nearest(b, size, px, py, taken) {
  let best = null, far = Infinity;
  for (let x = 0; x < b.cols; x++) for (let y = 0; y < b.rows; y++) {
    const d = (b.x0 + x * UNIT - px) ** 2 + (b.y0 + y * UNIT - py) ** 2; if (d < far && open(b, { size, x, y }, taken)) { far = d; best = { x, y }; }
  }
  return best;
}

/** Map id -> { x, y } of all that show on this board. Whoever can stand where it was saved does; what lies outside of this screen, over
 *  another one or over a gadget of another program comes to the nearest free place, the large ones first. What finds none is not in the
 *  answer. Nothing is written into the items: on a larger screen all are back. */
export function settle(items, b, others = []) {
  const at = new Map(), taken = plain(others), later = [], put = (it, p) => { at.set(it.id, { x: p.x, y: p.y }); taken.push(rectOf(b, { size: it.size, ...p })); };
  for (const it of items) open(b, it, taken) ? put(it, it) : later.push(it);
  const area = (it) => units(it.size)[0] * units(it.size)[1];
  for (const it of later.sort((p, q) => area(q) - area(p))) { const r = rectOf(b, it), p = nearest(b, it.size, r.x, r.y, taken); if (p) put(it, p); }
  return at;
}
/** What the others cover, as they stand on this screen now. */
function covered(items, b, others, without) { const at = settle(items, b, others); return [...plain(others), ...items.filter((i) => i.id !== without && at.has(i.id)).map((i) => rectOf(b, { size: i.size, ...at.get(i.id) }))]; }
/** The first free place from the upper left corner, downwards, then to the right; where it can, in line with small widgets. Null: none. */
export function free(items, b, size, others = []) {
  const taken = covered(items, b, others);
  for (const s of [2, 1]) for (let x = 0; x < b.cols; x += s) for (let y = 0; y < b.rows; y += s) if (open(b, { size, x, y }, taken)) return { x, y };
  return null;
}
/** The free place nearest to where `item` was let go: x, y are the upper left corner of its card in css px. Its own place counts as free. */
export const land = (items, b, item, x, y, others = []) => nearest(b, item.size, x, y, covered(items, b, others, item.id));
/** One step with an arrow: the next free place straight ahead, past others that stand in the way. Null: none. */
export function ahead(items, b, item, dx, dy, others = []) {
  const taken = covered(items, b, others, item.id);
  for (let n = 1, it; fits(b, it = { size: item.size, x: item.x + dx * n, y: item.y + dy * n }); n++) if (open(b, it, taken)) return { x: it.x, y: it.y };
  return null;
}

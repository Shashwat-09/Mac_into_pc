// Where the windows of Mission Control go: one scale for all, as large as fits, each as near as possible to its true place.
const MOST = .85;   // never larger than this: the windows are to look as if one had stepped back
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

/** The best cut of windows (sorted from top to bottom) into rows at this scale: the lowest one that is no wider than the field. */
function cut(list, scale, area, gap) {
  const best = [0], prev = [0];
  for (let end = 1; end <= list.length; end++) {
    best[end] = Infinity;
    let wide = -gap, high = 0;
    for (let start = end - 1; start >= 0; start--) {
      wide += list[start].w * scale + gap; high = Math.max(high, list[start].h * scale);
      if (wide > area.w + 1e-6) break;
      const all = best[start] + high + (start ? gap : 0);
      if (all < best[end] - 1e-9) { best[end] = all; prev[end] = start; }
    }
  }
  if (best[list.length] > area.h + 1e-6) return null;
  const rows = [];
  for (let end = list.length; end > 0; end = prev[end]) rows.unshift(list.slice(prev[end], end));
  return rows;
}

/** Puts `sizes` one after the other between `from` and `from + room`, each as near to its wish as the others let it. */
function line(sizes, wishes, from, room, gap) {
  const at = [], end = from + room;
  let next = from;
  sizes.forEach((s, i) => { at[i] = Math.max(next, wishes[i]); next = at[i] + s + gap; });
  next = end;
  for (let i = sizes.length - 1; i >= 0; i--) { at[i] = Math.min(at[i], next - sizes[i]); next = at[i] - gap; }
  return at;
}

/** Rows from top to bottom, in a row from left to right. Always finds places. */
function rows(windows, area, gap) {
  const list = [...windows].sort((a, b) => a.cy - b.cy);
  // A field too small for the gaps gets smaller ones.
  while (gap > 1 && !cut(list, 1e-3, area, gap)) gap /= 2;
  let lo = 1e-3, hi = MOST;
  if (cut(list, MOST, area, gap)) lo = MOST;
  else for (let i = 0; i < 24; i++) { const mid = (lo + hi) / 2; if (cut(list, mid, area, gap)) lo = mid; else hi = mid; }
  let found = cut(list, lo, area, gap) ?? [list];
  // Several cuts may allow this scale. The one whose longest row is shortest has rows of about the same length.
  for (let i = 0, short = 0, long = area.w; i < 16; i++) {
    const w = (short + long) / 2, even = cut(list, lo, { ...area, w }, gap);
    if (even && even.length <= found.length) { found = even; long = w; } else short = w;
  }
  for (const row of found) row.sort((a, b) => a.cx - b.cx);
  const highs = found.map((r) => Math.max(...r.map((w) => w.h)) * lo), left = area.h - highs.reduce((a, h) => a + h, 0) - gap * (highs.length - 1);
  let top = area.y;
  const slots = found.flatMap((row) => {
    const high = Math.max(...row.map((w) => w.h)) * lo + left / found.length;   // what is over is shared, for windows to stand higher or lower
    const lefts = line(row.map((w) => w.w * lo), row.map((w) => w.left(lo)), area.x, area.w, gap);
    const here = row.map((w, i) => ({ hwnd: w.hwnd, x: lefts[i], y: clamp(w.top(lo), top, top + high - w.h * lo), w: w.w * lo, h: w.h * lo }));
    top += high + gap;
    return here;
  });
  return { scale: lo, slots };
}

/** The same with columns, for tall windows beside small ones. */
function columns(windows, area, gap) {
  const turned = windows.map((w) => ({ hwnd: w.hwnd, w: w.h, h: w.w, cx: w.cy, cy: w.cx, left: w.top, top: w.left }));
  const { scale, slots } = rows(turned, { x: area.y, y: area.x, w: area.h, h: area.w }, gap);
  return { scale, slots: slots.map((s) => ({ hwnd: s.hwnd, x: s.y, y: s.x, w: s.h, h: s.w })) };
}

/** Every window begins at its true place, and those that cover each other move apart. Null: at this scale they do not all fit. */
function apart(windows, scale, area, gap) {
  const all = windows.map((w) => ({ hwnd: w.hwnd, x: w.left(scale), y: w.top(scale), w: w.w * scale, h: w.h * scale }));
  if (all.some((s) => s.w > area.w || s.h > area.h)) return null;
  // More than nine tenths full: no use in trying.
  if (all.reduce((sum, s) => sum + (s.w + gap) * (s.h + gap), 0) > .92 * (area.w + gap) * (area.h + gap)) return null;
  const inside = (s) => { s.x = clamp(s.x, area.x, area.x + area.w - s.w); s.y = clamp(s.y, area.y, area.y + area.h - s.h); };
  all.forEach(inside);
  const ways = new Map();
  for (let turn = 0; turn < 200; turn++) {
    let free = true;
    for (let i = 0; i < all.length; i++) for (let j = i + 1; j < all.length; j++) {
      const a = all[i], b = all[j], dx = b.x + b.w / 2 - a.x - a.w / 2, dy = b.y + b.h / 2 - a.y - a.h / 2;
      const ox = (a.w + b.w) / 2 + gap - Math.abs(dx), oy = (a.h + b.h) / 2 + gap - Math.abs(dy);
      if (ox < .01 || oy < .01) continue;
      free = false;
      // The shorter way out. After a while a pair stays with its way, or it would go to and fro for ever.
      const key = i * 1000 + j;
      let across = ox * area.h / area.w <= oy;
      if (turn > 60) { if (ways.has(key) && turn % 65) across = ways.get(key); ways.set(key, across); }
      const push = (across ? ox : oy) / 2 * 1.04, sign = (across ? dx : dy) < 0 ? -1 : 1;
      if (across) { a.x -= push * sign; b.x += push * sign; } else { a.y -= push * sign; b.y += push * sign; }
      inside(a); inside(b);
    }
    if (free) return { scale, slots: all };
  }
  return null;
}

/** windows: [{hwnd, x, y, w, h}] at their true places on `screen`, the front one first -> { scale, slots: [{hwnd, x, y, w, h}] }, slots in reading order. */
export function layout(windows, area, screen, gap = 13) {
  if (!windows.length || area.w <= 0 || area.h <= 0) return { scale: 1, slots: [] };
  // How far a window stands from the left and the top of the screen, of the way it can go there, is what it keeps.
  const share = (at, size, room) => room - size > 1 ? clamp(at / (room - size), 0, 1) : .5;
  const list = windows.map((o) => {
    const w = { hwnd: o.hwnd, w: Math.max(1, o.w), h: Math.max(1, o.h) }, sx = share(o.x, w.w, screen.w), sy = share(o.y, w.h, screen.h);
    return { ...w, cx: o.x + w.w / 2, cy: o.y + w.h / 2, left: (k) => area.x + sx * (area.w - w.w * k), top: (k) => area.y + sy * (area.h - w.h * k) };
  });
  const lines = [rows(list, area, gap), columns(list, area, gap)];
  let best = lines[0].scale >= lines[1].scale * .97 ? lines[0] : lines[1];
  // Moving apart looks more natural and often leaves the windows larger. When it finds nothing, the lines are good.
  for (let i = 0; i <= 16; i++) {
    const k = MOST * (best.scale * .97 / MOST) ** (i / 16), found = apart(list, k, area, gap);
    if (found) { best = found; break; }
  }
  return { scale: best.scale, slots: reading(middle(best.slots, area)) };
}

/** All together in the middle of the field, as on the Mac. Among each other they lie as before. */
function middle(slots, area) {
  const over = (at, size) => { const a = Math.min(...slots.map((s) => s[at])), b = Math.max(...slots.map((s) => s[at] + s[size])); return area[at] + area[size] / 2 - (a + b) / 2; };
  const dx = over("x", "w"), dy = over("y", "h");
  return slots.map((s) => ({ ...s, x: s.x + dx, y: s.y + dy }));
}

/** The same picture in a field that begins further down: every window stays in its column, and all shrink alike by what the height needs. */
export function lower(slots, area) {
  if (!slots.length) return slots;
  const k = Math.min(1, area.h / (Math.max(...slots.map((s) => s.y + s.h)) - Math.min(...slots.map((s) => s.y))));
  return middle(slots.map((s) => ({ hwnd: s.hwnd, x: s.x + s.w * (1 - k) / 2, y: s.y * k, w: s.w * k, h: s.h * k })), area);
}

/** From top to bottom and in a row from left to right, for Tab and for screen readers. */
function reading(slots) {
  const left = [...slots].sort((a, b) => a.y - b.y), out = [];
  while (left.length) {
    const first = left[0], row = left.filter((s) => s.y + s.h / 2 < first.y + first.h);
    if (!row.includes(first)) row.push(first);
    row.sort((a, b) => a.x - b.x);
    for (const s of row) { out.push(s); left.splice(left.indexOf(s), 1); }
  }
  return out;
}

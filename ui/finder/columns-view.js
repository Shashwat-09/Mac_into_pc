// Folder beside folder: what is chosen in one column is shown in the next.
import { div, span, image, sign, nameSpan, dots, only, sentence } from "./views.js";
import { same, newSel } from "./select.js";
import { pane } from "./pane.js";

const widths = [];   // as the user drew them, for as long as the window lives
export function columnsView(c) {
  const wrap = div("v-cols v-ground"), cols = []; let last = null, timer = 0, dead = false, at = null;
  const indexOf = (p) => cols.findIndex((x) => x.pane === p);
  const make = (path, n) => {
    const grip = div("v-grip"), col = { path, items: [], turn: null, note: div("v-note"), el: div("v-col") }, size = () => { col.el.style.width = (widths[n] ?? 220) + "px"; };
    col.pane = c.pane({
      cls: "v-rows", type: 13, label: path.split("\\").filter(Boolean).pop(), path: () => path,
      grid: (w, h, n, bar) => ({ cols: 1, x: 6, y: 5, pitch: Math.max(1, w - 6 - Math.max(1, 6 - bar)), rowH: 22, headH: 30, gap: 6, end: 6 }),
      make(cell) { cell.pic = image(); cell.name = nameSpan(""); cell.cloud = sign("cloud", "v-cloud"); cell.dots = dots(); cell.go = sign("right", "v-go"); cell.append(span("v-grab hot", div("v-pic", cell.pic), cell.name), cell.cloud, cell.dots, cell.go); },
      fill(cell, { entry: e }, i, p) {
        const name = c.name(e), tags = c.dots(cell.dots, e); c.tint(cell.pic, e); c.picture(cell.pic, e, 16, { photos: ["image"] }); c.fit(cell.name, name, p.lay.g.pitch - 36 - (e.is_dir ? 18 : 0) - (e.online_only ? 20 : 0) - (tags ? 14 + 5 * tags : 0), 13);
        cell.go.hidden = !e.is_dir; cell.cloud.hidden = !e.online_only; cell.classList.toggle("dim", e.hidden); cell.setAttribute("aria-label", `${name}, ${e.type_name}${c.tagWords(e)}`);
      },
      nameBox: (r) => ({ x: r.x + 23, y: r.y + 1, w: r.w - 26 }),
    });
    grip.setAttribute("aria-hidden", "true");
    grip.onpointerdown = (e) => { if (e.button) return; e.preventDefault(); grip.setPointerCapture(e.pointerId); const from = e.clientX - col.el.offsetWidth; grip.onpointermove = (m) => { widths[n] = Math.max(140, Math.min(480, m.clientX - from)); size(); }; };
    grip.onpointerup = grip.onpointercancel = () => { grip.onpointermove = null; };
    grip.ondblclick = () => { delete widths[n]; size(); };
    size(); col.note.hidden = true; col.el.append(col.pane.el, col.note, grip); wrap.append(col.el); return col;
  };
  const fill = (col, items, keep, first = true) => { col.items = items; col.note.hidden = true; col.pane.set(...c.rows(items), { keep, first }); };
  const cut = (n) => { for (const x of cols.splice(n)) { x.turn = null; if (c.active === x.pane) c.active = cols.at(-1)?.pane ?? null; x.pane.stop(); x.el.remove(); } };
  const end = () => { last?.pane.stop(); last = null; };
  /** As far to the newest column as the one with the choice stays whole. */
  const newest = (calm = c.calm()) => { const now = cols[indexOf(c.active)]?.el; if (now) wrap.scrollTo({ left: Math.min(wrap.scrollWidth - wrap.clientWidth, now.offsetLeft), behavior: calm ? "auto" : "smooth" }); };
  const eye = new ResizeObserver(() => newest(true)); eye.observe(wrap);
  /** Reads a column. `turn` is this question: the answer to an older one, or for a column that is gone, is dropped. */
  const ask = async (col, keep) => {
    const turn = col.turn = {}; let items = null, error = null;
    try { items = (await c.api.list(col.path)).items; } catch (e) { error = sentence(e); }
    if (dead || col.turn !== turn) return;
    const active = c.active === col.pane;
    fill(col, items ?? [], keep && !error);
    if (error) { if (active) end(); cut(cols.indexOf(col) + 1); col.note.textContent = error; col.note.hidden = false; } else if (keep) settle(col);
    if (active) c.choose(col.pane, col.pane.sel, false);
  };
  /** What was open beside a folder that is gone closes. */
  const settle = (col) => { const n = cols.indexOf(col), next = cols[n + 1]; if (next && !col.items.some((e) => same(e.path, next.path))) { end(); cut(n + 1); if (c.active === col.pane) chosen(col.pane); } };
  const chosen = (p) => {
    const n = indexOf(p); if (n < 0) return;
    const set = [...p.sel.set], e = set.length === 1 ? p.rows[p.at.get(set[0])]?.entry : null, k = e && JSON.stringify([e, c.name(e), c.tags(e)]);
    if (e?.is_dir && same(cols[n + 1]?.path, e.path)) { end(); cut(n + 2); const next = cols[n + 1].pane; if (next.sel.set.size) { next.sel = newSel(); next.paint(); } }
    else if (e && c.opts.about && last?.key === k) cut(n + 1);
    else {
      end(); cut(n + 1); clearTimeout(timer);
      // A short wait: holding an arrow key must not read every folder on the way.
      if (e?.is_dir) { const col = make(e.path, n + 1); cols.push(col); fill(col, [], false); timer = setTimeout(() => { if (cols.includes(col)) ask(col, false); }, 50); newest(); }
      else if (e && c.opts.about) { last = { key: k, pane: pane(c, { cls: "v-last" }) }; wrap.append(last.pane.el); last.pane.show([e]); newest(); }
    }
    if (at !== p) newest();
    at = p; c.at(cols.at(-1).path);
  };
  const enter = (p, k) => { if (k == null) return; p.el.focus({ preventScroll: true }); c.choose(p, only(k)); };
  c.root.append(wrap);
  return {
    panes: () => cols.map((x) => x.pane), chosen, stays: (e) => e.is_dir,
    show(keep, order) {
      if (!keep) { end(); cut(0); cols.push(make(c.folder.path, 0)); c.active = cols[0].pane; fill(cols[0], c.folder.items, false); return c.at(c.folder.path); }
      fill(cols[0], c.folder.items, true, order); settle(cols[0]);
      for (const x of cols.slice(1)) order ? ask(x, true) : fill(x, x.items, true, false);
      chosen(c.active);
    },
    side(way, p) {
      const to = cols[indexOf(p) + way]?.pane;
      if (to) enter(to, way < 0 ? [...to.sel.set][0] : c.first(to));
      return way < 0 || p.sel.set.size > 0;   // nothing chosen yet: the first one
    },
    fresh(p) { const n = indexOf(p); if (n > 0) ask(cols[n], true); },
    spring(e) { const col = cols.find((x) => x.pane.at.has(e.path)); if (col) c.choose(col.pane, only(e.path), false); return true; },
    redo() { if (last) { last.key = ""; chosen(c.active); } },
    stop() { dead = true; clearTimeout(timer); eye.disconnect(); end(); cut(0); wrap.remove(); },
  };
}

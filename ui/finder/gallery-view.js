// One large picture, all others small in a strip under it. The facts stand in the pane beside it (pane.js).
import { div, image, only, showsItself } from "./views.js";
import { same } from "./select.js";
import { stage } from "./pane.js";

export function galleryView(c) {
  const big = stage(c), wrap = div("v-gallery", big.box); let shown = "";
  const p = c.pane({
    cls: "v-strip", type: 13, across: true,
    grid: (w, h, n) => ({ cols: Math.max(1, n), x: Math.max(12, (w - n * 58) / 2), y: 0, pitch: 58, rowH: 64, headH: 0 }),
    make(cell) { cell.pic = image(); cell.append(div("v-pic hot", cell.pic)); },
    fill(cell, { entry: e }) { c.tint(cell.pic, e); c.picture(cell.pic, e, 48); cell.classList.toggle("dim", e.hidden); cell.setAttribute("aria-label", `${c.name(e)}, ${e.type_name}${c.tagWords(e)}`); cell.title = c.name(e); },
    nameBox: (r) => ({ x: Math.max(4, Math.min(r.x - 62, p.lay.width - 184)), y: r.y + 20, w: 180 }),
  });
  wrap.append(p.el); c.root.append(wrap); c.active = p;
  p.el.addEventListener("wheel", (e) => { if (!e.deltaX && e.deltaY && !e.ctrlKey) { p.el.scrollLeft += e.deltaY; e.preventDefault(); } }, { passive: false });
  const draw = (force) => {
    const list = p.rows.filter((r) => p.sel.set.has(r.key)).map((r) => r.entry), e = list.find((x) => x.path === p.sel.lead) ?? list[0], k = JSON.stringify([e, e && c.tags(e)[0]]);
    if (k === shown && !force) return; shown = k;
    big.show(e, e && showsItself(e) ? 1024 : 256);
  };
  return {
    panes: () => [p], chosen: () => draw(), redo: () => draw(true),
    show(keep, order, removed) {
      const old = p.rows, was = [...p.sel.set], [rows] = c.rows(c.folder.items); p.set(rows, [{ name: null, from: 0, to: rows.length }], { keep, first: order }); c.at(c.folder.path);
      // Only after the person's own delete does the choice move on to the neighbour. Gone for another reason: nothing is chosen.
      if (!keep || !was.length || p.sel.set.size || !was.every((k) => removed.some((r) => same(r, k)))) return;
      const i = old.findIndex((r) => r.key === was[0]), next = old.slice(i).find((r) => p.at.has(r.key)) ?? old.slice(0, i).findLast((r) => p.at.has(r.key));
      if (next) c.choose(p, only(next.key));
    },
    /** A folder that was just opened begins with its first item. */
    ready(fresh) { const k = p.rows[0]?.key; if (fresh && !p.sel.set.size && k) c.choose(p, only(k)); else draw(); },
    stop() { big.stop(); p.stop(); wrap.remove(); },
  };
}

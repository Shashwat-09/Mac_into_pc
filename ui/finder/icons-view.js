// Icons on a grid, the name on two lines under each. A cell is 112 wide and high at size 64, and the next line begins 4 below it.
import { div, image, sign, nameSpan, dots, whole } from "./views.js";

export function iconsView(c) {
  const wide = () => Math.max(96, c.opts.size + 48), gap = () => Math.round(3 + c.opts.size / 18);   // from the picture to the name
  const p = c.pane({
    cls: "v-icons v-ground", type: 12,
    fit(w) { const d = devicePixelRatio, n = Math.round(w * d); return (n - ((n - Math.round(c.opts.size * d)) & 1)) / d; },   // so that the picture in the middle begins on a whole pixel
    lines: true, hot: [12, 4],
    grid(w) { const x = 8 + c.opts.size / 16, cols = Math.max(1, Math.floor((w - 2 * x) / wide())); return { cols, x, y: Math.round(13 + c.opts.size / 12), pitch: Math.max(1, (w - 2 * x) / cols), rowH: Math.round(c.opts.size * 1.1875 + 40), headH: 38, gap: 6, end: 10 }; },
    make(cell) { cell.pic = image(); cell.name = nameSpan("hot"); cell.dots = dots(); cell.cloud = sign("cloud", "v-cloud"); cell.append(div("v-pic hot", cell.pic, cell.cloud), div("v-label", cell.dots, cell.name)); },
    fill(cell, { entry: e }) {
      const s = c.opts.size, air = whole(5), name = c.name(e), tags = c.dots(cell.dots, e);
      cell.pic.parentNode.style.width = cell.pic.parentNode.style.height = s + 2 * air + "px"; cell.pic.parentNode.style.padding = air + "px"; cell.pic.parentNode.style.setProperty("--fold", Math.round(s * .19) + "px"); cell.name.parentNode.style.marginTop = gap() - 5 + "px";
      c.tint(cell.pic, e); c.picture(cell.pic, e, s); c.fit(cell.name, name, wide() - 8 - (tags ? 10 + 5 * tags : 0), 12, 2);
      cell.cloud.hidden = !e.online_only; cell.classList.toggle("dim", e.hidden); cell.setAttribute("aria-label", `${name}, ${e.type_name}${c.tagWords(e)}`);
    },
    nameBox: (r) => ({ x: r.x + r.w / 2, y: r.y + 4 + c.opts.size + gap(), w: wide() + 6 }),
  });
  c.root.append(p.el); c.active = p;
  return {
    panes: () => [p],
    show(keep, order) { p.set(...c.rows(c.folder.items), { keep, first: order }); c.at(c.folder.path); },
    stop: p.stop,
  };
}

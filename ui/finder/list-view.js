// Rows with date, size and kind. A triangle opens a folder in its place. What a search found has a second line: where it is.
import { div, span, image, sign, nameSpan, dots, only, sentence } from "./views.js";
import { sortEntries, dateWords, sizeWords } from "./select.js";

export function listView(c) {
  const open = new Map();   // path -> { items, error }: an answer counts only while its record is still the one in here
  const head = div("v-listhead"), wrap = div("v-list", head); let cols = [], nameW = 200, drawn = "", dead = false;
  const part = (cls) => { const s = span(cls); s.setAttribute("role", "gridcell"); return s; };
  const indent = (row) => 16 + row.depth * 16, high = () => c.opts.found ? 36 : 20;
  const drawHead = (w) => {
    const { sort } = c.opts, date = sort.by === "created" ? ["created", "Date Created"] : ["modified", "Date Modified"];
    cols = [["name", "Name"], [...date, 178, 380], ["size", "Size", 84, 480], ["kind", "Kind", 164, 640]].filter((x) => !x[3] || w >= x[3]);
    nameW = w - cols.reduce((n, x) => n + (x[2] ?? 0), 0);
    const k = JSON.stringify([w, cols, sort]); if (k === drawn) return; drawn = k;
    wrap.style.setProperty("--row", w + "px"); wrap.style.setProperty("--cols", cols.map((x) => x[2] ? x[2] + "px" : "minmax(0, 1fr)").join(" "));
    head.replaceChildren(...cols.map(([by, text]) => {
      const cell = div(""), b = document.createElement("button"), on = sort.by === by; b.type = "button"; b.append(text); b.dataset.by = by; b.classList.toggle("on", on);
      if (on) b.append(sign(sort.down ? "chevron" : "up"));
      b.setAttribute("aria-label", `Sort by ${text}` + (on ? sort.down ? ", now descending" : ", now ascending" : ""));
      b.onclick = () => c.api.sort?.(by, on ? !sort.down : by !== "name" && by !== "kind");
      cell.setAttribute("role", "columnheader"); cell.setAttribute("aria-sort", !on ? "none" : sort.down ? "descending" : "ascending"); cell.append(b);
      return cell;
    }));
  };
  const p = c.pane({
    cls: "v-rows v-ground", role: "treegrid", item: "row", type: 13, stripes: true,
    grid(w, h, n, bar) { w = Math.max(1, w - 10 - Math.max(2, 10 - bar)); drawHead(w); wrap.style.setProperty("--h", high() + "px"); return { cols: 1, x: 10, y: 5, pitch: w, rowH: high(), headH: 34, gap: 8, end: 6 }; },
    make(cell) {
      cell.tri = span("v-tri", sign("right")); cell.pic = image(); cell.name = nameSpan(""); cell.second = span("v-second"); cell.second.dir = "auto"; cell.cloud = sign("cloud", "v-cloud"); cell.dots = dots();
      cell.first = part("v-first"); cell.first.append(cell.tri, span("v-grab hot", div("v-pic", cell.pic), span("v-names", cell.name, cell.second)), cell.cloud, cell.dots);
      cell.date = part("v-more"); cell.size = part("v-more v-size"); cell.kind = part("v-more"); cell.append(cell.first, cell.date, cell.size, cell.kind);
    },
    fill(cell, row, i, pane) {
      const e = row.entry, pad = indent(row), g = cell.classList, from = pane.lay.blocks.find((x) => i < x.to).from;
      g.toggle("odd", (i - from) % 2 === 1); g.toggle("note", !e); g.toggle("dim", !!e?.hidden); g.toggle("open", !!e && open.has(e.path));
      cell.first.style.paddingLeft = pad - 16 + "px"; cell.tri.style.visibility = e?.is_dir ? "" : "hidden"; cell.setAttribute("aria-level", row.depth + 1);
      cell.date.hidden = !e || cols.length < 2; cell.size.hidden = !e || cols.length < 3; cell.kind.hidden = !e || cols.length < 4; cell.cloud.hidden = !e?.online_only; cell.pic.parentNode.hidden = !e; if (!e) cell.dots.hidden = true;
      const tags = e ? c.dots(cell.dots, e) : 0, second = c.opts.found && e?.second || "", room = (e ? nameW : pane.lay.g.pitch) - pad - 30 - (e?.online_only ? 22 : 0) - (tags ? 14 + 5 * tags : 0), name = e ? c.name(e) : row.note, date = e ? dateWords(c.opts.sort.by === "created" ? e.created : e.modified, c.now(), c.opts.h24) : "", size = e ? sizeWords(e.is_dir ? null : e.size) : "";
      cell.date.textContent = date; cell.size.textContent = size; cell.kind.textContent = e?.type_name ?? "";
      e?.is_dir ? cell.setAttribute("aria-expanded", open.has(e.path)) : cell.removeAttribute("aria-expanded");
      cell.setAttribute("aria-label", e ? [name, second, e.type_name, date, e.is_dir ? "" : size].filter(Boolean).join(", ") + c.tagWords(e) : name);
      if (e) { c.tint(cell.pic, e); c.picture(cell.pic, e, 16, { photos: ["image"] }); } else { c.pics.drop(cell.pic); cell.removeAttribute("aria-selected"); }
      c.fit(cell.name, name, room, 13); cell.second.hidden = !second; c.fit(cell.second, second, room, 11);
    },
    nameBox: (r, row) => ({ x: r.x + indent(row) + 16, y: r.y + (c.opts.found ? row.entry.second ? 1 : 8 : 0), w: Math.max(60, nameW - indent(row) - 20) }),
  });
  // The head stands outside of what scrolls, but belongs to the table.
  head.id = "head-" + crypto.randomUUID(); head.setAttribute("role", "row"); p.el.setAttribute("aria-owns", head.id);
  wrap.append(p.el); c.root.append(wrap); c.active = p;

  const below = (rows, e, depth) => {
    const o = open.get(e.path); if (!o) return;
    if (o.error) rows.push({ key: "?" + e.path, note: o.error, depth, parent: e.path });
    for (const x of sortEntries(o.items ?? [], c.opts.sort)) { rows.push({ key: x.path, entry: x, depth, parent: e.path }); below(rows, x, depth + 1); }
  };
  const draw = (keep, first = true) => p.set(...c.rows(c.folder.items, below), { keep, first });
  const ask = async (path) => {
    const o = { items: open.get(path)?.items ?? null, error: null }; open.set(path, o);
    let items = null, error = null;
    try { items = (await c.api.list(path)).items; } catch (e) { error = sentence(e); }
    if (dead || open.get(path) !== o) return;
    o.items = items; o.error = error; draw(true); c.choose(p, p.sel, false);
  };
  const under = (k, path) => { for (let r = p.rows[p.at.get(k)]; r; r = p.rows[p.at.get(r.parent)]) if (r.parent === path) return true; return false; };
  const toggle = (e, on = !open.has(e.path)) => {
    if (!e.is_dir || on === open.has(e.path)) return;
    if (on) { ask(e.path); return draw(true); }
    const inside = [...p.sel.set].some((k) => under(k, e.path));
    open.delete(e.path); draw(true); c.choose(p, inside && !p.sel.set.size ? only(e.path) : p.sel, false);
  };
  return {
    panes: () => [p], toggle,
    show(keep, order) {
      if (!keep) open.clear();
      draw(keep, order); c.at(c.folder.path);
      for (const path of [...open.keys()]) if (!p.at.has(path)) open.delete(path); else if (order) ask(path);
    },
    side(way) {
      const row = p.rows[p.at.get(p.sel.lead)]; if (!row?.entry) return true;
      const dirs = [...p.sel.set].map((k) => p.rows[p.at.get(k)].entry).filter((e) => e.is_dir);
      if (way > 0) for (const e of dirs) toggle(e, true);
      else if (dirs.some((e) => open.has(e.path))) for (const e of dirs) toggle(e, false);
      else if (row.parent) c.choose(p, only(row.parent));
      return true;
    },
    /** After a rename inside an opened folder only we know that it has to be read again. */
    fresh(pane, e) { const r = p.rows[p.at.get(e.path)]; if (r?.parent) ask(r.parent); },
    spring(e, tri) { if (tri) toggle(e, true); return tri; },
    stop() { dead = true; p.stop(); wrap.remove(); },
  };
}

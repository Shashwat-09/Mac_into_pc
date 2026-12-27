// Activity: processor, memory and storage.
import { el, setText } from "../kit.js";
import { put, ring, svg } from "./batteries.js";

// The last two minutes of the processor, one memory for all widgets of the page. The app is silent while nothing changes, so a
// short silence is no gap, a long one is.
const SPAN = 120_000, MOST = 60, GAP_MS = 9000, past = []; let heard = null;
function hear(s) {
  const v = s?.hardware?.cpu; if (s === heard || !Number.isFinite(v)) return; heard = s;
  const t = Date.now(), end = past.at(-1);
  if (end && t < end.t) past.length = 0;                       // the clock of the PC was set back
  if (end && t - end.t < 1000 && past.length) end.v = v; else past.push({ t, v });
  while (past.length > MOST || past[0].t < t - SPAN) past.shift();
}
const W = 148, H = 84;
function line(all) {
  if (!all.length) return "";
  const t = Date.now(), last = all.at(-1).t, end = t - last < GAP_MS ? last : t, n = (v) => +v.toFixed(1), list = all.filter((p) => p.t >= end - SPAN); let d = "";
  list.forEach((p, i) => { const go = i && p.t - list[i - 1].t < GAP_MS; d += `${go ? "L" : "M"}${n(W - (end - p.t) / SPAN * W)} ${n(H - Math.max(0, Math.min(100, p.v)) / 100 * H)}${go ? "" : "h.1"}`; });
  return d;
}
const SAMPLE = {
  hardware: { cpu: 23, mem_percent: 61, mem_used_gb: 9.8, mem_total_gb: 15.6 }, disks: [{ name: "OS", path: "C:\\", free: 212e9, total: 512e9 }],
  past: () => Array.from({ length: 60 }, (_, i) => ({ t: Date.now() - (59 - i) * 2000, v: 22 + 14 * Math.sin(i / 5) + 9 * Math.sin(i / 1.7) + 34 * Math.exp(-(((i - 38) / 4) ** 2)) })),
};
const CHIP = "M8.4 6h7.2A2.4 2.4 0 0 1 18 8.4v7.2a2.4 2.4 0 0 1-2.4 2.4H8.4A2.4 2.4 0 0 1 6 15.6V8.4A2.4 2.4 0 0 1 8.4 6zM10 10h4v4h-4zM9.5 3v3M14.5 3v3M9.5 18v3M14.5 18v3M3 9.5h3M3 14.5h3M18 9.5h3M18 14.5h3";
const STICK = "M3.4 7h17.2a.9.9 0 0 1 .9.9v2.2a1.7 1.7 0 0 0 0 3.4v2.6a.9.9 0 0 1-.9.9H3.4a.9.9 0 0 1-.9-.9v-2.6a1.7 1.7 0 0 0 0-3.4V7.9a.9.9 0 0 1 .9-.9zM7.4 10.2v3M12 10.2v3M16.6 10.2v3";
const share = (v) => Number.isFinite(v) ? Math.max(0, Math.min(100, Math.round(v))) : null;
const pct = (v) => v == null ? "\u2013" : `${v}%`, said = (v) => v == null ? "not known" : `${v} percent`;
/** Counted as in our Finder: a GB is 1,000 MB. */
const free = (n) => n >= 999.5e9 ? `${(n / 1e12).toFixed(1)} TB free` : n >= 9.95e9 ? `${Math.round(n / 1e9)} GB free` : `${(n / 1e9).toFixed(1)} GB free`;

export const system = {
  kind: "system", name: "Activity", says: "Processor, memory and storage.", sizes: ["s", "m"], needs: ["disks"],
  make(ctx) {
    let node, draw;
    if (ctx.size === "s") {
      const dial = (name, what, sign) => { const r = ring(60, 5, sign), n = el("span", { class: "wl-big", "aria-hidden": "true" }), cell = el("div", { class: "wl-dial", role: "img", "data-what": what }, r.node, n, el("span", { class: "wl-small", "aria-hidden": "true" }, name)); return { cell, set(v) { r.set(v); setText(n, pct(v)); put(cell, "aria-label", `${name}, ${said(v)}`); } }; };
      const cpu = dial("Processor", "cpu", CHIP), mem = dial("Memory", "mem", STICK);
      node = el("div", { class: "wl-dials" }, cpu.cell, mem.cell);
      draw = (h) => { cpu.set(share(h?.cpu)); mem.set(share(h?.mem_percent)); };
    } else {
      const now = el("span", { class: "wl-now" }), path = svg("path", { class: "wl-line" }), graph = svg("svg", { class: "wl-graph", viewBox: `0 0 ${W} ${H}`, role: "img" }, path);
      const bar = (name, what) => { const fill = el("i"), words = el("span", { class: "wl-small" }); return { fill, words, node: el("div", { class: "wl-row", "data-what": what }, el("b", {}, name), el("div", { class: "wl-bar", "aria-hidden": "true" }, fill), words), set(v, text) { fill.style.transform = `translateX(${(v ?? 0) - 100}%)`; setText(words, text); } }; };
      const mem = bar("Memory", "mem"), disk = bar("Storage", "disk");
      node = el("div", { class: "wl-two" }, el("div", { class: "wl-cpu", "data-what": "cpu" }, el("b", {}, "Processor"), now, graph), el("div", { class: "wl-rows" }, mem.node, disk.node));
      draw = (h, disks, list) => {
        const v = share(h?.cpu), gb = Number.isFinite(h?.mem_used_gb) && h.mem_total_gb > 0, d = disks?.find((x) => /^c:/i.test(x?.path)) ?? disks?.[0], whole = d?.total > 0 && Number.isFinite(d.free);
        setText(now, pct(v)); put(graph, "aria-label", `The processor over the last two minutes, now ${said(v)}`); put(path, "d", line(list));
        mem.set(share(h?.mem_percent), gb ? `${h.mem_used_gb.toFixed(1)} of ${h.mem_total_gb.toFixed(1)} GB` : "\u2013");
        disk.set(whole ? share(100 - d.free / d.total * 100) : null, whole ? free(d.free) : "\u2013"); put(disk.node, "title", whole ? `${d.name || "Disk"} (${d.path})` : "");
      };
    }
    if (ctx.preview) draw(SAMPLE.hardware, SAMPLE.disks, SAMPLE.past());
    else {
      const show = () => { if (ctx.data.seen) draw(ctx.data.status?.hardware, ctx.data.disks, past); };
      ctx.on("status", (s) => { hear(s); show(); }); ctx.on("disks", show); ctx.on("seen", show);
    }
    return { node };
  },
};

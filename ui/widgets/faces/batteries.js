// Batteries: this PC and its Bluetooth devices as rings. Activity draws with the same ring.
import { el, setText } from "../kit.js";

export const svg = (tag, props = {}, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
/** One attribute, written only when it is another one: a status comes every 2 seconds and mostly brings nothing new. */
export const put = (n, name, v) => { if (n.getAttribute(name) !== String(v)) n.setAttribute(name, v); };
/** A share of a whole, from 12 o'clock on, with a sign in the middle. set(0 to 100, or null: only the empty ring; gap: so much of the
 *  whole stays free on each side of 12 o'clock, for something that stands there). */
export function ring(size, wide, d = "") {
  const at = { cx: size / 2, cy: size / 2, r: (size - wide) / 2, "stroke-width": wide, pathLength: 100 };
  const arc = svg("circle", { class: "wl-arc", ...at, "stroke-dasharray": "100 200", transform: `rotate(-90 ${size / 2} ${size / 2})` }), mark = svg("path", { d });
  const node = el("div", { class: "wl-ring", style: `width:${size}px;height:${size}px` }, svg("svg", { class: "wl-round", viewBox: `0 0 ${size} ${size}`, "aria-hidden": "true" }, svg("circle", { class: "wl-track", ...at }), arc), svg("svg", { class: "wl-sign", viewBox: "0 0 24 24", "aria-hidden": "true" }, mark));
  // Round ends would leave a dot where nothing is.
  const set = (v, gap = 0) => {
    arc.style.visibility = v > 0 ? "" : "hidden"; put(arc, "transform", `rotate(${-90 + gap * 3.6} ${size / 2} ${size / 2})`);
    put(arc, "stroke-dashoffset", 100 - Math.min(100, v || 0) * (100 - 2 * gap) / 100);
  };
  set(null); return { node, set, sign: (d) => put(mark, "d", d) };
}

const box = (x, y, w, h, r) => `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1-${r} ${r}h${2 * r - w}a${r} ${r} 0 0 1-${r}-${r}v${2 * r - h}a${r} ${r} 0 0 1 ${r}-${r}z`;
const SIGNS = {
  laptop: box(4.5, 5, 15, 10.5, 1.8) + "M2.5 18.7h19",
  headphones: "M4.6 15v-2.6a7.4 7.4 0 0 1 14.8 0V15" + box(3.4, 14, 4, 6, 1.7) + box(16.6, 14, 4, 6, 1.7),
  mouse: box(7, 3.4, 10, 17.2, 5) + "M12 7v3.2",
  keyboard: box(2.4, 6.4, 19.2, 11.2, 2.2) + "M6.3 10.2h.01M9.2 10.2h.01M12 10.2h.01M14.8 10.2h.01M17.7 10.2h.01M8.6 14h6.8",
  phone: box(7, 2.8, 10, 18.4, 2.4) + "M10.7 18.2h2.6",
  pen: "M4.4 19.6l1-4.5L16.3 4.2a1.9 1.9 0 0 1 2.7 0l.8.8a1.9 1.9 0 0 1 0 2.7L8.9 18.6zM14.2 6.3l3.5 3.5",
  gamepad: "M7.6 7.2h8.8a5 5 0 0 1 4.9 4.1l.7 3.7a2.4 2.4 0 0 1-4.3 1.9l-1.6-2.1H7.9l-1.6 2.1A2.4 2.4 0 0 1 2 15l.7-3.7a5 5 0 0 1 4.9-4.1zM8.4 9.7v3M6.9 11.2h3M14.6 12.3h.01M16.7 10.3h.01",
  other: box(3, 7.6, 16, 8.8, 2.4) + "M21.6 10.8v2.4M6.4 10.6v2.8M9.6 10.6v2.8",
};
const LEFT = 20, OUT = 10;
/** The share of the ring that the bolt and the round end beside it take, on each side of 12 o'clock. */
const BOLT = 7;
const own = (v) => typeof v === "string" && Object.hasOwn(SIGNS, v) ? v : "other";
const share = (v) => Math.max(0, Math.min(100, Math.round(v)));
/** This PC first, then the others by name. Of more than four those that need a cable first. */
function all(status, devices) {
  const b = status?.battery, list = Number.isFinite(b?.percent) ? [{ name: "Laptop", kind: "laptop", percent: share(b.percent), charging: !!b.charging, first: true }] : [];
  for (const d of devices ?? []) if (Number.isFinite(d?.percent)) list.push({ name: d.name || "Device", kind: own(d.kind), percent: share(d.percent) });
  return list.sort((a, z) => !!z.first - !!a.first || a.percent - z.percent).slice(0, 4).sort((a, z) => !!z.first - !!a.first || a.name.localeCompare(z.name, "en", { numeric: true }));
}
const SAMPLE = [["Laptop", "laptop", 82, true], ["Headphones", "headphones", 64], ["Keyboard", "keyboard", 18], ["Mouse", "mouse", 45]].map(([name, kind, percent, charging]) => ({ name, kind, percent, charging }));

export const batteries = {
  kind: "batteries", name: "Batteries", says: "The charge of this PC and of Bluetooth devices.", sizes: ["s", "m"], needs: ["devices"],
  make(ctx) {
    const places = Array.from({ length: 4 }, () => {
      const r = ring(ctx.size === "m" ? 60 : 56, 5), text = el("span", { class: "wl-big", "aria-hidden": "true" });
      r.node.append(svg("svg", { class: "wl-bolt", viewBox: "0 0 12 12", "aria-hidden": "true" }, svg("path", { d: "M7 .6 2.4 6.9h2.9L4.7 11.4 9.6 5H6.5z" })));
      return { ...r, set: (v, charging) => r.set(v, charging ? BOLT : 0), text, cell: el("div", { class: "wl-bat" }, r.node, ...(ctx.size === "m" ? [text] : [])) };
    });
    const rings = el("div", { class: "wl-bats" }, ...places.map((p) => p.cell));
    const none = el("div", { class: "wl-none", hidden: true }, svg("svg", { class: "wl-sign", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: SIGNS.other })), el("b", {}, "No Batteries"), el("p", {}, "Bluetooth devices that tell their charge appear here."));
    let drawn = null;
    const draw = (list) => {
      const key = JSON.stringify(list); if (key === drawn) return; drawn = key;
      none.hidden = !!list.length; rings.hidden = !list.length;
      places.forEach((p, i) => {
        const d = list[i], c = p.cell; p.set(d?.percent ?? null, d?.charging); p.sign(d ? SIGNS[d.kind] : ""); setText(p.text, d ? `${d.percent}%` : "");
        c.dataset.level = !d ? "none" : d.percent <= OUT ? "out" : d.percent <= LEFT ? "low" : "good"; c.classList.toggle("charging", !!d?.charging);
        if (!d) { for (const a of ["role", "aria-label", "title"]) c.removeAttribute(a); return; }
        put(c, "role", "img"); put(c, "aria-label", `${d.name}, ${d.percent} percent${d.charging ? ", charging" : ""}`); put(c, "title", `${d.name}, ${d.percent}%`);
      });
    };
    if (ctx.preview) draw(SAMPLE);
    else for (const what of ["status", "devices"]) ctx.on(what, () => draw(all(ctx.data.status, ctx.data.devices)));
    return { node: [rings, none] };
  },
};

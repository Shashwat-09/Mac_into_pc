// The settings window: every drawing in it. All of them are our own, in the colours of the theme (--pane, --mark, --tint).
import { el, ic } from "../panel/parts.js";

const root = document.documentElement;

// ---------- drawings ----------
export const svg = (w, h, ...shapes) => {
  const node = (tag, a) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const k in a) n.setAttribute(k, a[k]); return n; };
  const s = node("svg", { viewBox: `0 0 ${w} ${h}`, width: w, height: h, "aria-hidden": "true" });
  // A shape is [tag, attributes]; lists of shapes, however deep, are taken apart.
  const put = (x) => typeof x[0] === "string" ? s.append(node(...x)) : x.forEach(put);
  shapes.forEach(put);
  return s;
};
const R = (x, y, width, height, rx, fill, o = 1) => ["rect", { x, y, width, height, rx, fill, "fill-opacity": o }];
const C = (cx, cy, r, fill, o = 1) => ["circle", { cx, cy, r, fill, "fill-opacity": o }];
const ring = (cx, cy, r, stroke, width, o = 1) => ["circle", { cx, cy, r, fill: "none", stroke, "stroke-width": width, "stroke-opacity": o }];
const arc = (d, stroke, width) => ["path", { d, fill: "none", stroke, "stroke-width": width, "stroke-linecap": "round" }];
const TINT = "var(--tint)", PANE = "var(--pane)", MARK = "var(--mark)", WHITE = "#ffffff", BLACK = "#000000";
const row6 = (y, on) => Array.from({ length: 6 }, (_, i) => C(22.6 + i * 13.4, y, 4.9, on.includes(i) ? TINT : MARK, on.includes(i) ? 1 : .14));

/** Light or dark: a menu with its chosen row at the upper left, a window with its three lights at the lower right. */
export function desk(dark) {
  const [glass, pane] = dark ? ["#1b1f4a", "#15161b"] : ["#eef4ff", WHITE];
  return svg(68, 45, dark ? R(0, 0, 68, 45, 0, "#0a0a2e", .5) : R(0, 0, 68, 45, 0, WHITE, .12),
    R(0, 0, 68, 6, 0, dark ? BLACK : WHITE, dark ? .3 : .4), C(4.6, 3, 1.3, WHITE, .95), R(8, 2.1, 7, 1.8, .9, WHITE, .8),
    R(3, 8.4, 38, 13.6, 3.4, glass, dark ? .82 : .78), R(4.8, 10.2, 34.4, 7.2, 2.2, TINT),
    ["path", { d: "M19 45V31a7 7 0 0 1 7-7h42v21z", fill: pane }], ["#ec7168", "#f5c04f", "#84cc56"].map((c, i) => C(29.6 + i * 10.4, 35.6, 3.1, c)));
}
/** The strip and the pieces of the Control Center, as a faint picture beside the words. */
export const pieces = () => {
  const G = "var(--faint)", g = "var(--g-card)", two = (x, y) => [R(x, y, 40, 19, 9.5, G), C(x + 9.5, y + 9.5, 6, g), R(x + 19, y + 6, 10, 1.6, .8, g), R(x + 19, y + 11, 15, 1.6, .8, g)];
  const s = svg(196, 82, ["rect", { x: 0, y: 0, width: 196, height: 10, fill: "url(#fades)" }], [0, 1, 2, 3, 4, 5].map((i) => C(96 + i * 10, 5, 2.3, g)), R(158, 3.4, 30, 3.2, 1.6, g),
    two(108, 14), [118, 138.5].map((x) => C(x, 46, 9.3, G)), R(151, 14, 41, 41, 8, G), R(155, 18, 14, 14, 3.5, g), [20, 24, 28].map((y, i) => R(172, y, [15, 11, 15][i], 1.5, .7, g)), two(108, 59), [161, 182.5].map((x) => C(x, 68.5, 9.3, G)), R(108, 80, 84, 6, 3, G));
  const fades = document.createElementNS(s.namespaceURI, "linearGradient");
  fades.id = "fades";
  for (const [offset, o] of [[0, 0], [.4, 1]]) { const stop = document.createElementNS(s.namespaceURI, "stop"); stop.setAttribute("offset", offset); stop.setAttribute("style", `stop-color: var(--faint); stop-opacity: ${o}`); fades.append(stop); }
  s.prepend(fades);
  return s;
};

/** The four control centers, small. */
export const centers = {
  mac() {
    const slab = (y) => [R(14, y, 84, 18, 7.5, PANE, .88), R(20, y + 4, 16, 2.2, 1.1, MARK, .8), R(20, y + 11, 72, 2, 1, MARK, .25), R(20, y + 11, 44, 2, 1, MARK, .9)];
    const pill = (y) => [R(14, y, 40, 18, 9, PANE, .88), C(23, y + 9, 5.6, TINT), R(31.5, y + 5.5, 15, 2.4, 1.2, MARK, .85), R(31.5, y + 10.5, 11, 2, 1, MARK, .4)];
    return svg(112, 138, pill(7), pill(29), R(58, 7, 40, 40, 8, PANE, .88), R(63, 12, 13, 13, 3, TINT), R(63, 29, 24, 2.4, 1.2, MARK, .85), R(63, 33.5, 17, 2, 1, MARK, .4), [67, 78, 89].map((x) => C(x, 41, 1.6, MARK, .8)),
      C(23.5, 60, 9, PANE, .88), C(44.5, 60, 9, WHITE), C(44.5, 60, 3.4, TINT), R(58, 51, 40, 18, 9, PANE, .88), C(67, 60, 4, MARK, .3), R(75, 58.8, 16, 2.4, 1.2, MARK, .8),
      slab(73), slab(95), [23, 45, 67, 89].map((x) => C(x, 125, 8, PANE, .88)), [23, 45, 67, 89].map((x) => C(x, 125, 2.4, MARK, .7)));
  },
  horizon() {
    const line = (y, w, lit) => [C(23, y, 3, lit ? TINT : MARK, lit ? 1 : .3), R(30, y - 1.2, w, 2.4, 1.2, MARK, .8), R(82, y - 3, 12, 6, 3, lit ? TINT : MARK, lit ? 1 : .25), C(lit ? 91 : 85, y, 2.3, WHITE)];
    const ruler = (y, lit) => [Array.from({ length: 21 }, (_, i) => R(18 + i * 3, y, 1.1, 8, .5, MARK, i < lit ? .95 : .25)), R(86, y + 2.3, 8, 3.4, 1.7, MARK, .8)];
    const half = (x, y, lit) => [C(x, y, 2.6, lit ? TINT : MARK, lit ? 1 : .3), R(x + 6, y - 2.6, 16, 2.2, 1.1, MARK, .8), R(x + 6, y + 1.2, 9, 1.8, .9, MARK, .4)];
    const figure = (x, lit) => [R(x, 112, 14, 3, 1.5, MARK, .8), Array.from({ length: 6 }, (_, i) => C(x + 1 + i * 3.4, 121, 1.1, MARK, i < lit ? .9 : .25))];
    return svg(112, 138, R(11, 7, 90, 124, 9, PANE, .9), R(11, 7, 90, 124, 9, "#2f8fff", .13), R(18, 13, 20, 3.4, 1.7, MARK, .9), R(42, 13, 13, 3.4, 1.7, MARK, .35), C(84, 14.7, 3, MARK, .3), C(92, 14.7, 3, MARK, .3),
      line(29, 26, true), line(41, 22, false), ruler(52, 12), ruler(66, 16), half(21, 86, true), half(60, 86, false), half(21, 99, false), half(60, 99, true), figure(18, 2), figure(46, 4), figure(74, 5));
  },
  aurora() {
    const bar = (y, w) => [R(18, y, 76, 14, 7, MARK, .13), R(18, y, w, 14, 7, MARK, .82), C(26, y + 7, 2.4, PANE), R(82, y + 5.8, 6, 2.4, 1.2, MARK, .6)];
    const gauge = (x, d) => [ring(x, 116, 7, MARK, 2.6, .18), arc(d, TINT, 2.6)];
    return svg(112, 138, R(11, 7, 90, 124, 11, PANE, .9), R(18, 14, 18, 3.4, 1.7, MARK, .9), R(40, 14, 12, 3.4, 1.7, MARK, .35), [76, 84, 92].map((x) => C(x, 15.7, 3, MARK, .2)),
      [18, 58].map((x, i) => [R(x, 26, 36, 15, 7.5, MARK, .1), C(x + 7.5, 33.5, 4.8, i ? MARK : TINT, i ? .25 : 1), R(x + 15, 30.6, 15, 2.2, 1.1, MARK, .8), R(x + 15, 34.8, 10, 1.8, .9, MARK, .4)]),
      bar(47, 40), bar(66, 54), row6(94, [1, 4]), gauge(28, "M28 109a7 7 0 0 1 7 7"), gauge(56, "M56 109a7 7 0 0 1 0 14"), gauge(84, "M84 109a7 7 0 1 1-7 7"));
  },
  deck() {
    const tall = (x, h) => [R(x, 26, 16, 58, 7, MARK, .13), R(x, 84 - h, 16, h, 7, MARK, .82), C(x + 8, 77, 2.4, PANE)];
    return svg(112, 138, R(11, 7, 90, 124, 9, PANE, .9), R(18, 14, 18, 3.4, 1.7, MARK, .9), R(40, 14, 12, 3.4, 1.7, MARK, .35),
      [26, 57].map((y, i) => [R(18, y, 38, 27, 7, i ? MARK : TINT, i ? .13 : 1), C(27, y + 9.5, 3.4, i ? MARK : WHITE, i ? .5 : 1), R(24, y + 18, 20, 2.4, 1.2, i ? MARK : WHITE, .9)]),
      tall(60, 30), tall(79, 42), row6(99, [0, 3]), R(18, 117, 40, 2.6, 1.3, MARK, .5), C(84, 118.3, 3.4, MARK, .25), C(93, 118.3, 3.4, MARK, .25));
  },
};

/** An app icon in one of the four styles: a compass of ours. */
export function tile(style) {
  const face = (round, one, two) => [ring(15, 15, 8.6, round, 2), ["path", { d: "M20 10l-3.3 6.6-3.3-3.3z", fill: one }], ["path", { d: "M10 20l3.3-6.6 3.3 3.3z", fill: two }]];
  const base = (fill, o) => R(0, 0, 30, 30, 0, fill, o), shine = ["path", { d: "M0 0h30v11Q15 16 0 11z", fill: WHITE, "fill-opacity": .1 }];
  return svg(30, 30, {
    default: () => [base("#3b8df5"), shine, face(WHITE, "#ffd84d", "#dcecff")],
    dark: () => [base("#161618"), shine, face("#4ba3ff", "#ffcf3f", "#8e939c")],
    clear: () => [base("#8a8a8e"), shine, face("#f1f1f3", WHITE, "#d6d6da")],
    tinted: () => [base(TINT), shine, face("#ffffff", "#ffffff", "#cfe2ff")],
  }[style]());
}

/** The ends of the slider "Liquid Glass": two sheets, clear and tinted. */
export const sheets = (full) => full
  ? svg(17, 14, R(.5, .5, 12, 9.5, 3, MARK, .45), ["rect", { x: 3.5, y: 3.5, width: 13, height: 10, rx: 4.5, fill: MARK, "fill-opacity": .52, stroke: "var(--g-card)", "stroke-width": 1 }])
  : svg(17, 14, ["rect", { x: 1, y: 1, width: 11, height: 8.5, rx: 2.5, fill: "none", stroke: MARK, "stroke-opacity": .6, "stroke-width": 1.1 }], ["rect", { x: 4, y: 4, width: 12, height: 9, rx: 4, fill: "none", stroke: MARK, "stroke-opacity": .6, "stroke-width": 1.1 }]);

const COLORS = ["#2f8fff", "#34c759", "#ff9230", "#a550a7", "#ff5257", "#00b5c8", "#6155f5"];
export function launcher(full) {
  const grid = (x, y, nx, ny, step, r) => Array.from({ length: nx * ny }, (_, i) => R(x + (i % nx) * step, y + Math.floor(i / nx) * step, r, r, r * .23, COLORS[(i * 3 + Math.floor(i / nx)) % 7]));
  const shelf = [R(47, 97, 66, 11, 4, PANE, .75), Array.from({ length: 6 }, (_, i) => R(50.5 + i * 10.4, 99, 7, 7, 1.7, COLORS[(i * 2) % 7]))];
  return full
    ? svg(160, 112, R(0, 0, 160, 112, 0, BLACK, .34), R(60, 9, 40, 7, 3.5, WHITE, .35), grid(20.5, 25, 7, 4, 18, 11), [74, 80, 86].map((x, i) => C(x, 104, 1.4, WHITE, i ? .4 : 1)))
    : svg(160, 112, R(0, 0, 160, 5, 0, BLACK, .3), R(33, 13, 94, 76, 8, PANE, .92), R(40, 19, 42, 5, 2.5, MARK, .3), R(40, 29, 12, 4, 2, TINT), R(54, 29, 14, 4, 2, MARK, .2), R(70, 29, 11, 4, 2, MARK, .2), grid(40.5, 39, 6, 3, 14, 9), shelf);
}

/** A folder in the four views of the Finder. */
export const views = {
  icons: () => svg(84, 56, R(0, 0, 84, 56, 0, PANE, .9), Array.from({ length: 8 }, (_, i) => { const x = 9 + (i % 4) * 18, y = 9 + Math.floor(i / 4) * 21; return [R(x, y, 12, 10, 2.4, i % 3 ? TINT : MARK, i % 3 ? 1 : .3), R(x + 1, y + 13, 10, 2, 1, MARK, .45)]; })),
  list: () => svg(84, 56, R(0, 0, 84, 56, 0, PANE, .9), Array.from({ length: 5 }, (_, i) => { const y = 7 + i * 9; return [R(5, y - 2, 74, 8, 2.4, MARK, i % 2 ? .08 : 0), R(9, y, 5, 4, 1.2, TINT), R(18, y + .8, 24, 2.4, 1.2, MARK, .6), R(60, y + .8, 14, 2.4, 1.2, MARK, .25)]; })),
  columns: () => svg(84, 56, R(0, 0, 84, 56, 0, PANE, .9), [28, 56].map((x) => R(x, 0, .8, 56, 0, MARK, .2)), R(3, 13, 22, 7, 2.4, TINT), R(31, 22, 22, 7, 2.4, TINT), [0, 1, 2].map((c) => [0, 1, 2, 3].map((i) => (c === 2 ? i < 1 : c || i !== 1) && (c !== 1 || i !== 2) ? R(6 + c * 28, 6.6 + i * 9, 14, 2.4, 1.2, MARK, .5) : R(6 + c * 28, 6.6 + i * 9, c === 2 ? 0 : 14, 2.4, 1.2, WHITE, 1))), R(62, 18, 16, 20, 2.4, MARK, .2)),
  gallery: () => svg(84, 56, R(0, 0, 84, 56, 0, PANE, .9), R(20, 6, 44, 30, 3, TINT), C(32, 16, 3.4, WHITE, .85), ["path", { d: "M22 34l12-11 8 7 7-9 13 13z", fill: WHITE, "fill-opacity": .6 }], [0, 1, 2, 3, 4, 5].map((i) => R(10 + i * 11, 42, 8.4, 8, 1.8, MARK, i === 2 ? .7 : .22))),
};

/** The menu bar with the island in its middle. */
export function islandView() {
  const word = (x, w) => R(x, 14, w, 4, 2, WHITE, .9);
  return el("div", { class: "isle", "aria-hidden": "true" }, svg(482, 80, R(0, 0, 482, 32, 0, BLACK, .24), C(20, 16, 6, WHITE, .95), word(36, 32), word(80, 16), word(108, 18), word(138, 20), [350, 372, 394].map((x) => C(x, 16, 4, WHITE, .9)), word(410, 58),
    R(176, 0, 130, 27, 13.5, BLACK), R(176, 0, 130, 13, 0, BLACK), C(192, 14, 4.5, "#ff9f0a"), [276, 281, 286, 291].map((x, i) => R(x, [11, 8, 10, 12][i], 2.4, [6, 12, 8, 4][i], 1.2, "#ff9f0a"))));
}

// ---------- signs that our font does not have ----------
const L = (d, w = 1.7) => ["path", { d, fill: "none", stroke: "currentColor", "stroke-width": w, "stroke-linecap": "round", "stroke-linejoin": "round" }];
const F = (d) => ["path", { d, fill: "currentColor" }];
const dot = (x, y, r) => C(x, y, r, "currentColor");
const petals = Array.from({ length: 8 }, (_, i) => ["ellipse", { cx: 12, cy: 6.6, rx: 2.7, ry: 3.9, transform: `rotate(${i * 45} 12 12)`, fill: "none", stroke: "currentColor", "stroke-width": 1.3 }]);
/** Teeth, a ring and three spokes. */
const gear = [Array.from({ length: 18 }, (_, i) => ["path", { d: "M12 1.5v2.4", transform: `rotate(${i * 20} 12 12)`, stroke: "currentColor", "stroke-width": 1.4, "stroke-linecap": "round" }]),
  ring(12, 12, 7.7, "currentColor", 1.4), ring(12, 12, 2, "currentColor", 1.2), [90, 210, 330].map((a) => ["path", { d: "M12 10V4.3", transform: `rotate(${a} 12 12)`, stroke: "currentColor", "stroke-width": 1.2 }])];
const SIGNS = {
  settings: gear,
  clock: [dot(12, 12, 9.4), ["path", { d: "M12 6.6V12h4", fill: "none", stroke: "var(--c)", "stroke-width": 1.7, "stroke-linecap": "round", "stroke-linejoin": "round" }]],
  access: [L("M12 2.6a9.4 9.4 0 1 0 0 18.8a9.4 9.4 0 1 0 0-18.8z", 1.5), dot(12, 7.3, 1.6), L("M7.4 10.3l3.2.8v2.9l-1.5 4.2M16.6 10.3l-3.2.8v2.9l1.5 4.2M10.6 11.1h2.8v3h-2.8z", 1.4)],
  battery: [["rect", { x: 1.6, y: 6.6, width: 18.4, height: 10.8, rx: 3.4, fill: "none", stroke: "currentColor", "stroke-width": 1.4 }], R(3.7, 8.7, 14.2, 6.6, 1.7, "currentColor"), F("M21.3 10v4c.9-.3 1.4-1.1 1.400-2s-.5-1.700-1.400-2z")],
  half: [["circle", { cx: 12, cy: 12, r: 9.2, fill: "none", stroke: "currentColor", "stroke-width": 2 }], F("M12 7a5 5 0 0 0 0 10z"), F("M12 3v4a5 5 0 0 1 0 10v4a9 9 0 0 0 0-18z")],
  laptop: [L("M5.5 5.5h13a1 1 0 0 1 1 1v9.5h-15V6.5a1 1 0 0 1 1-1z", 1.5), L("M2.5 18.3h19", 1.9)],
  disk: [F("M6.2 5.5h11.6l2.7 7.2H3.5z"), F("M3 14.3h18v2.7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM16.8 15.9a.9.9 0 1 0 0 1.8a.9.9 0 1 0 0-1.8z")],
  flower: [...petals, dot(12, 12, 1.7)],
  date: [L("M4.5 5.5h15a1.2 1.2 0 0 1 1.2 1.2v11.6a1.2 1.2 0 0 1-1.2 1.2h-15a1.2 1.2 0 0 1-1.2-1.2V6.7a1.2 1.2 0 0 1 1.2-1.2z", 1.5), F("M3.5 5.5h17v4h-17z"), ...[7.5, 12, 16.5].map((x) => dot(x, 12.7, 1.1)), dot(7.5, 16.3, 1.1), dot(12, 16.3, 1.1)],
  login: [...[6.5, 12, 17.5].flatMap((y) => [dot(4.8, y, 1.3), L(`M9 ${y}h11`, 1.7)])],
  update: [L("M19.8 9.5a8.3 8.3 0 1 0 .4 4.3", 1.8), F("M21.8 4.5v6.3h-6.3z"), L("M12 7.8v4.6l3 1.9", 1.7)],
};
export const sign = (name) => { if (!SIGNS[name]) return ic(name); const s = svg(24, 24, SIGNS[name]); s.classList.add("own-sign"); return s; };
/** A photo with a plus at its corner. */
export const addPhoto = () => svg(38, 30, ["path", { d: "M27.5 23.5H5A3.2 3.2 0 0 1 1.8 20.3V5A3.2 3.2 0 0 1 5 1.8h24A3.2 3.2 0 0 1 32.2 5v9", fill: "none", stroke: "currentColor", "stroke-width": 2, "stroke-linecap": "round" }], dot(9.4, 8.6, 2.5),
  F("M3.5 20.6l7-6.3 4.3 3.4L23 10.3l7 6.2a8 8 0 0 0-4.8 6H5a1.8 1.8 0 0 1-1.5-1.9z"), dot(30.6, 22.6, 6.4), ["path", { d: "M30.6 19.4v6.4M27.4 22.6h6.4", stroke: "var(--g-page)", "stroke-width": 1.6, "stroke-linecap": "round" }]);
/** The small coloured square with a white sign. */
export function chip(name, colour, cls = "") {
  const n = el("span", { class: "chip " + cls, "aria-hidden": "true" }, sign(name));
  n.style.setProperty("--c", colour);
  return n;
}

// ---------- our scenes, as still pictures ----------
const studio = await import("../scenes/index.js").catch(() => null);   // without it: grey tiles
export const SCENES = studio?.SCENES ?? [["dunes", "Dunes"], ["bay", "Bay"], ["silk", "Silk"], ["aurora", "Aurora"]].map(([id, name]) => ({ id, name }));
const stills = new Map();    // "id dark" -> a finished picture, or null
let drawing = Promise.resolve();
/** One after the other, and only on a page that is looked at: each needs the graphics card for a moment. both: day at the left, night at the right. */
export function fillSeats(mine) {
  drawing = drawing.then(async () => {
    const dark = root.dataset.theme === "dark";
    for (const { id, art, both } of mine) {
      const key = both ? id : `${id} ${dark}`;
      if (art.dataset.is === key || !studio) continue;
      const faces = [];
      for (const night of both ? [false, true] : [dark]) {
        const name = `${id} ${night}`;
        if (!stills.has(name)) stills.set(name, await paintStill(id, night, art).catch((e) => { console.warn("scene", id, e); return null; }));
        faces.push(stills.get(name));
      }
      if (!faces[0]) continue;
      const { width, height } = faces[0], copy = el("canvas", { width, height, "aria-hidden": "true" }), c = copy.getContext("2d");
      c.drawImage(faces[0], 0, 0);
      if (faces[1]) c.drawImage(faces[1], width / 2, 0, width / 2, height, width / 2, 0, width / 2, height);
      art.replaceChildren(copy, ...(both ? [sign("half")] : [])); art.dataset.is = key;
    }
  });
}
async function paintStill(id, dark, art) {
  const canvas = el("canvas", { width: 320, height: 200, "aria-hidden": "true" }), copy = el("canvas", { width: 320, height: 200 });
  art.replaceChildren(canvas);   // in the page: a scene may ask how large it is shown
  const run = await studio.start(canvas, id, { fps: 1, still: true, dark });
  copy.getContext("2d").drawImage(canvas, 0, 0, 320, 200);
  run?.stop?.(); canvas.remove();
  return copy;
}

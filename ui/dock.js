// The dock. Every position is computed from numbers: the page is measured only when its size changes and when a label or a sheet opens.
import { call, on, iconUrl, packUrl, peekUrl, sharp, thumbUrl, wallpaperUrl, dress, relight } from "./bridge.js";
import { contrast, glass } from "./glass.js";
import { glyph } from "./icons.js";
import { folderIcon, followIcon } from "./finder/folders.js";
import { box, plan, rise, shorten, spots } from "./dock/fan.js";

const GROW = .6, REACH = 3;                        // magnification: 1.6 times under the pointer, gone three icons further
// The size of the Dock is that of the whole picture of an icon. Measured on a Mac at 54: tile 43.5, from one to the next 58, plate 74,
// under the tiles 15.2 of it, at the ends of the row 15.5, at the divider 26.3 more. All but the last number (under the plate) are parts of that size.
const SEEN = 103 / 128, PITCH = 58 / 54, HIGH = 74 / 54, LOW_PAD = 15.2 / 54, PAD = 15.5 / 54, CUT = 26.3 / 54, EDGE = 5;
const AIR = 128 / 103;                             // a finished icon is a tile of 103 in a picture of 128
const VIEWS = { key: "stack-views", all: ["fan", "grid"] }, SHOWS = { key: "stack-shows", all: ["folder", "stack"] };
const HOVER_MS = 350, NOTE_MS = 6000, WAVE_MS = 100, LAUNCH_MS = 8000, HOP_MS = 640, HOP = 22;
const APPS = "all-apps", DATE = "date", BIN = "bin", EXPLORER = /(^|[\\/])explorer\.exe$|microsoft\.windows\.explorer$/i;
const PICTURE = ["image", "video", "pdf"];
// s: an icon, pad: at the ends of the row inside the plate, low and over: under and above the icons, tile: the size as chosen. All are whole pixels of the screen.
const G = { W: innerWidth, H: innerHeight, dpr: 0, tile: 54, s: 43, big: 70, pitch: 58, pad: 15, low: 15, over: 15, edge: EDGE, top: 0, L: 0, R: 0, tL: 0, tR: 0, plate: 74, round: 23, cap: 52, first: 0, zone: 0 };

// ---------- small things ----------
const $ = (s) => document.querySelector(s), root = document.documentElement;
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const snap = (n) => Math.round(n * devicePixelRatio) / devicePixelRatio;
const send = (name, args) => Promise.resolve(call(name, args)).catch((e) => console.warn(name, e));
const why = (e, fallback) => typeof e === "string" && e.trim() && e.length <= 90 ? e : fallback;
const setText = (n, s) => { if (n.textContent !== s) n.textContent = s; };
function el(tag, props = {}, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) k.startsWith("on") ? n.addEventListener(k.slice(2), v) : v !== false && v != null && n.setAttribute(k, v === true ? "" : v);
  n.append(...kids);
  return n;
}
const ic = (name) => el("i", { class: "ic", "aria-hidden": "true" }, glyph(name));
/** An <img> that tries the next source, or becomes the last fallback element. */
function picture(src, ...fallbacks) {
  const i = new Image(); i.alt = ""; i.draggable = false; i.src = src;
  i.onerror = () => { const n = fallbacks.shift(); i.classList.remove("thumb"); if (typeof n === "string") i.src = n; else if (n) { n.classList.add(...i.classList); i.replaceWith(n); } };
  return i;
}
// Commands that fail are tried again after 1, 2, 4 ... 30 s. A failure while a try is already planned changes nothing.
const waits = {}, tries = {};
function later(key, fn) {
  if (tries[key]) return;
  waits[key] = Math.min(30, (waits[key] ?? .5) * 2);
  tries[key] = setTimeout(() => { delete tries[key]; fn(); }, waits[key] * 1000);
}
const settled = (key) => { clearTimeout(tries[key]); delete tries[key]; delete waits[key]; };

// ---------- the plate: clear glass. The desktop itself shines through this window; the plate only lays a trace of grey on it.
// While a window lies behind it, Windows blurs that live, inside the plate and under this page: see lens(). ----------
const plate = $("#plate"), sheet = $("#pop"), body = $("#pop > .body"), fly = $("#pop > .fly");
const from = $(".from"), to = $(".to"), ends = [$(".left"), $(".middle"), $(".stop"), $(".right")];
let paper = null, tone = "dark", dressedAs = "";   // paper: the wallpaper as a bitmap
const calm = ["(prefers-reduced-transparency: reduce)", "(prefers-contrast: more)", "(forced-colors: active)"].map((q) => matchMedia(q));
for (const m of calm) m.addEventListener("change", () => restyle());
const wanted = () => { const s = theme.settings(); return { want: s.theme ?? "auto", skin: calm.some((m) => m.matches) ? "solid" : s.skin ?? "glass", dark: theme.look().dark }; };

/** The wallpaper fills the whole screen, centred, as Windows does; the bottom of this window is the bottom of the screen. */
function lay(map, left, top) {
  if (!paper) return map;
  const sw = Math.max(screen.width, G.W), sh = Math.max(screen.height, G.H), k = Math.max(sw / paper.width, sh / paper.height);
  map.w = paper.width * k; map.h = paper.height * k;
  map.x = (sw - map.w) / 2 - left; map.y = (sh - map.h) / 2 - (sh - G.H + top);
  return map;
}
const PART = 8;                                    // px of the screen for each sample of the wallpaper
// Measured on a Mac: the light plate is a quarter of a light grey; the dark one is a trace that even lightens a dark wallpaper, and darkens a bright one.
const TINT = { light: () => [161, .26], dark: (mid) => { const k = clamp((mid - 80) / 60, 0, 1); return [100 - 56 * k, .16 + .14 * k]; } };
const STRONG = { light: 161, dark: 44 }, MOST_TINT = .74, MORE_TINT = .5, SOFT = .62, INKS = { light: [0, 0, 0, .92], dark: [255, 255, 255, .94] }; // as in dock.css
let strip = [], middle = [], veil = null;          // the wallpaper behind the dots from left to right, and behind the middle of the tiles; what lies on it: least (how much), c (its colour), deep (that when more is needed)
function paint() {
  const o = wanted(), solid = o.skin === "solid", now = o.want === "auto" ? (o.dark ? "dark" : "light") : o.want;
  strip = []; middle = [];
  if (paper) {
    // Three rows, each as high as the room under the tiles: the first lies behind their middle, the last behind the dots.
    const n = Math.max(1, Math.ceil(G.W / PART)), x = new OffscreenCanvas(n, 3).getContext("2d", { willReadFrequently: true }), m = lay({}, 0, G.H - G.edge - 3 * G.low);
    x.drawImage(paper, m.x / PART, m.y / G.low, m.w / PART, m.h / G.low);
    const px = x.getImageData(0, 0, n, 3).data, row = (y) => Array.from({ length: n }, (_, i) => [...px.slice((y * n + i) * 4, (y * n + i) * 4 + 3)]);
    middle = row(0); strip = row(2);
  }
  const mine = strip.slice(Math.floor(G.tL / PART), Math.ceil(G.tR / PART) + 1), avg = [0, 1, 2].map((c) => mine.reduce((a, v) => a + v[c], 0) / Math.max(1, mine.length)), mid = (avg[0] + avg[1] + avg[2]) / 3;
  const k = clamp(+(root.dataset.amount ?? 50) / 100, 0, 1); // the slider "Liquid Glass"
  const [grey, trace] = TINT[now](mid), hue = (g) => avg.map((v) => clamp(g + (v - mid) * .7, 0, 255));
  const a = o.skin === "smoke" ? MOST_TINT : k < .5 ? trace * (.5 + k) : trace + (MOST_TINT - trace) * (k - .5) * 2;
  veil = solid ? null : { least: a, c: hue(a > trace + .1 ? STRONG[now] : grey), deep: hue(STRONG[now]) };
  root.dataset.theme = now; relight();
  $("#glass").classList.toggle("no-glass", solid); lens();
  if (now !== tone) { tone = now; high.restyle({ want: tone }); }
  marks();
}
/** The dots are dark on the light plate and light on the dark one, as on the Mac. On a wallpaper where that is hard to see the
 *  plate gets a little more colour, and when even that does not help all dots take the other ink. */
let marked = "";
const behind = (row, it) => row[clamp(Math.round(it.tx / PART), 0, row.length - 1)];
const mix = (g, c, a) => g.map((v, i) => v + (c[i] - v) * a), hue = (a) => (a > veil.least ? veil.deep : veil.c);
/** Over a blurred window nobody knows the colours: so much of this grey that the dots are seen on white and on black. */
const FROST = { light: [200, .55], dark: [44, .56] };
const clear = (ink, g, part = INKS[ink][3]) => contrast(mix(g, INKS[ink], part), g);
function marks() {
  const frost = frosted && !!veil;
  host.classList.toggle("frosted", frost);
  if (frost) {
    const [g, a] = FROST[tone], c = `rgb(${g} ${g} ${g} / ${Math.max(a, veil.least).toFixed(3)})`; // more where the user wants more: the slider, or smoke
    for (const it of items.values()) it.shutter?.classList.remove("other");
    if (marked !== c) { marked = c; root.style.setProperty("--veil", c); host.classList.remove("other", "muted"); }
    return;
  }
  const under = veil ? [...items.values()].filter((it) => it.d.windows.length).map((it) => behind(strip, it)).filter(Boolean) : [];
  const unseen = (a, ink, part) => under.filter((c) => clear(ink, mix(c, hue(a), a), part) < 3.1).length;
  let a = veil?.least ?? 1;
  while (a < MORE_TINT && unseen(a, tone)) a += .02;
  const other = unseen(a, tone) > under.length / 2;
  if (other) a = veil.least;
  const colour = veil ? `rgb(${hue(a).map(Math.round).join(" ")} / ${a.toFixed(3)})` : "var(--ground)";
  // The arrow of an open folder stands on a lighter tile than the dots, so it chooses its ink for itself.
  for (const it of items.values()) if (it.shutter) { const c = veil && behind(middle, it), g = c && mix(mix(c, hue(a), a), [255, 255, 255], TILE_WHITE); it.shutter.classList.toggle("other", !!g && clear(tone, g) < 3.2); }
  // On a dark wallpaper the light dots are a little muted.
  const muted = tone === "dark" && !other && !!veil && !unseen(a, tone, SOFT), now = [colour, other, muted].join();
  if (marked === now) return;
  marked = now;
  root.style.setProperty("--veil", colour); host.classList.toggle("other", other); host.classList.toggle("muted", muted);
}
/** Puts the plate at rest where the layout wants it, and paints it when it lies over something else than before. */
let painted = "";
function placePlate() {
  plate.style.left = G.tL + "px"; plate.style.width = G.tR - G.tL + "px";
  const now = [G.W, G.H, G.plate, G.tL, G.tR].join();
  if (painted !== now) { painted = now; paint(); }
}
/** The live blur. One call at a time, always with the newest place: while the icons grow the plate changes with every frame. */
let backed = false, frosted = false, lensAt = "", lensBusy = false, plateAt = [0, 0];
const SINKS = 48;                                  // as #shelf.away in dock.css: so far below its height it goes
const plateTop = () => snap(G.H - G.edge - G.plate);
const lensNow = () => JSON.stringify({ plate: backed && veil ? { x: plateAt[0], y: plateTop(), w: plateAt[1] - plateAt[0], h: G.plate, r: G.round } : null, low: away ? G.plate + SINKS : 0, still: reduced.matches });
/** news: Rust said something. After a failure only that or the timer asks again; the pointer would ask with every frame. */
async function lens(news) {
  if (lensBusy || tries.lens && !news || !backed && !frosted && !lensAt) return;
  lensBusy = true;
  try {
    for (let now; (now = lensNow()) !== lensAt;) {
      const there = await call("dock_glass", JSON.parse(now)) === true;
      lensAt = now;
      if (there !== frosted) { frosted = there; marks(); }
    }
    if (!backed) lensAt = "";
    settled("lens");
  } catch (e) { console.warn("dock_glass", e); lensAt = ""; later("lens", lens); } finally { lensBusy = false; }
}
let drawnAt = "";
function movePlate(l, r) {
  l = snap(l); r = snap(r); plateAt = [l, r]; lens();
  const now = [l, r, G.W].join();
  if (drawnAt === now) return;
  drawnAt = now;
  const at = (e, x) => { e.style.transform = `translate3d(${x.toFixed(6)}px,0,0)`; }, cap = G.cap;
  const air = .005;                                // between the parts: an edge a rounding error too far would cover one more pixel, and a line would show
  at(from, l); at(to, r - G.W - l);
  at(ends[0], l - air); at(ends[1], l + cap + air); at(ends[2], r - l - 2 * cap - G.W - 2 * air); at(ends[3], r + air);
}

// ---------- the sheet above: one at a time ----------
const map = {};                                    // glass.js keeps this object: new numbers count from the next drawing on
const high = glass(sheet, { radius: () => (sheet.classList.contains("menu") ? 12 : 22), cover: () => (sheet.classList.contains("menu") ? .12 : 0), toned: () => { sheet.classList.toggle("on-white", root.hasAttribute("data-white")); root.removeAttribute("data-white"); relight(); } });
let turn = 0;
/** Reads the wallpaper (again) and draws. Without a picture both sheets are opaque. */
async function wallpaper(fresh) {
  const mine = ++turn, url = new URL(wallpaperUrl(), location.href);
  if (fresh) url.searchParams.set("v", Date.now());
  let got = null;
  try { const r = await fetch(url.href); if (r.ok) got = await createImageBitmap(await r.blob()); } catch (e) { console.warn("wallpaper", e); }
  if (mine !== turn) return got?.close();
  paper?.close(); paper = got;
  const o = wanted(); dressedAs = o.skin;
  paint(); lay(map, pop?.rect?.x ?? 0, pop?.rect?.y ?? 0);
  await high.show(paper && url.href, map, { ...o, want: tone });
}
function restyle() {
  const o = wanted();
  if (o.skin !== dressedAs) return wallpaper();    // a solid sheet has no picture yet
  paint(); high.restyle({ ...o, want: tone });
}
let drawn = "", pop = null;                        // pop: { kind, id, x, low, fill, held, back, rect, out, side, ... }
/** A note and window pictures that came by hovering leave the dock usable; menus and stacks do not. */
const blocks = () => !!pop && pop.kind !== "note" && !(pop.kind === "card" && !pop.held);
const inFly = () => !!pop?.out && fly.contains(document.activeElement);
const stops = (side = inFly()) => (pop ? [...(side ? fly : body).querySelectorAll(".go")] : []);
const onSheet = (n) => sheet.contains(n) && (!sheet.classList.contains("loose") || !!n.closest(".cell, .leaf"));
/** o: { kind, label, fill(body), id, x: its middle, low: gap to the bottom, held } */
function openPop(o) {
  const was = document.activeElement, away = sheet.hidden || sheet.classList.contains("away");
  closePop(false, true);
  pop = { ...o, back: was?.matches?.(".item:focus-visible") ? was : null };
  const list = o.kind === "menu";                  // it may get a second one beside it
  sheet.className = ["sheet", o.kind, (list || o.kind === "fan") && "loose", away && "away", ...["no-glass", "on-white"].filter((c) => sheet.classList.contains(c))].filter(Boolean).join(" ");
  sheet.setAttribute("role", { menu: "menu", note: "status" }[o.kind] ?? "dialog"); sheet.setAttribute("aria-label", o.label);
  body.style.cssText = "";
  fly.className = "fly"; fly.inert = fly.hidden = true; fly.replaceChildren();
  body.className = "body scroll" + (list ? " cell" : ""); body.replaceChildren(); body.scrollTop = 0; o.fill(body);
  const seen = !sheet.hidden; sheet.hidden = false;
  placePop(seen);
  sheet.classList.remove("away");
  if (o.kind !== "note" && (o.kind !== "card" || o.held)) (pop.back ? stops()[0] ?? sheet : sheet).focus({ preventScroll: true });
}
function placePop(seen = true) {
  if (!pop) return;
  sheet.style.bottom = pop.low + "px"; body.style.maxHeight = G.H - pop.low - 8 + "px";
  fly.style.marginTop = 0;
  const more = fly.hidden ? 0 : fly.offsetWidth + 3, all = sheet.offsetWidth, h = sheet.offsetHeight, w = all - more, bodyH = more ? body.offsetHeight : h;
  const left = pop.kind === "fan" ? Math.round(pop.x - pop.mid) : Math.round(clamp(pop.x - w / 2, 8, Math.max(8, G.W - w - 8))), turned = more > 0 && left + all > G.W - 8, x = turned ? left - more : left;
  sheet.classList.toggle("turned", turned); sheet.style.left = x + "px";
  pop.rect = { x: left, y: Math.floor(G.H - pop.low - bodyH), w, h: Math.ceil(bodyH) };
  pop.parts = pop.spots?.(left, G.H - pop.low - bodyH) ?? [pop.rect]; // a fan is mostly air: only its places take the mouse
  if (more) {                                      // its first line stands beside "Options"
    const top = clamp(Math.round(h - bodyH + head().getBoundingClientRect().top - body.getBoundingClientRect().top - 5), 0, h - fly.offsetHeight);
    fly.style.marginTop = top + "px";
    pop.side = { x: turned ? x : left + w, y: Math.floor(G.H - pop.low - h + top), w: more, h: fly.offsetHeight };
  }
  lay(map, x, G.H - pop.low - h);
  const now = all + "x" + h;
  if (seen && drawn === now) high.draw();          // another size is drawn by the ResizeObserver
  drawn = now;
  hot(); kick();                                   // the mouse must reach the sheet where it is now
}
// ---------- the small menu beside "Options" ----------
let flyTimer = 0;
const head = () => body.querySelector("[aria-haspopup]");
const calmFly = () => { clearTimeout(flyTimer); flyTimer = 0; };
/** by: it was opened or closed with a key, so the focus goes along. */
function showFly(on, by) {
  calmFly();
  if (!pop || fly.hidden) return;
  const h = head();
  if (!!pop.out !== on) {
    pop.out = on; fly.classList.toggle("cell", on); fly.inert = !on;
    h.classList.toggle("hot", on); h.setAttribute("aria-expanded", String(on));
    high.draw(); hot();
  }
  if (by) (on ? fly.querySelector(".go") : h).focus();
}
function options(...rows) {
  const on = !!pop.out;
  fly.replaceChildren(...rows); fly.hidden = false;
  return el("button", { class: `row go${on ? " hot" : ""}`, type: "button", role: "menuitem", "aria-haspopup": "menu", "aria-expanded": String(on), onclick: (e) => showFly(true, e.detail === 0) }, el("span", { class: "cut" }, "Options"), el("span", { class: "end" }, ic("right")));
}
// On its way there the pointer crosses other lines: they wait a moment.
body.addEventListener("pointermove", (e) => {
  const r = fly.hidden ? null : e.target.closest(".row");
  if (r && r === head()) showFly(true); else if (r && pop?.out) flyTimer ||= setTimeout(() => showFly(false), 220);
});
fly.addEventListener("pointermove", calmFly);

/** swap: another one opens at once in its place. */
function closePop(refocus, swap) {
  if (!pop) return;
  const { back, timer, closed } = pop; pop = null;
  clearTimeout(timer); calmFly(); closed?.();
  if (!swap) { sheet.classList.add("away"); setTimeout(() => { if (!pop) { sheet.hidden = true; body.replaceChildren(); fly.replaceChildren(); } }, 130); }
  if (refocus && back?.isConnected) back.focus(); else if (sheet.contains(document.activeElement)) document.activeElement.blur();
  if (!swap) { hot(); kick(); }
}

// ---------- own drawings: 100 units = the side of a tile ----------
const svg = (tag, props, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
/** The outline of a tile, as app/src/icons.rs cuts the icons of apps: each corner is three curves, given as distances from the two edges. */
const BENDS = [[1.5287, 0], [1.0885, 0], [.8684, 0], [.6315, .0749], [.3728, .1691], [.1691, .3728], [.0749, .6315], [0, .8684], [0, 1.0885], [0, 1.5287]].map((p) => p.map((v) => v * 25.5));
const TILE = "M" + [[(a, b) => [100 - a, b], 0], [(a, b) => [100 - a, 100 - b], 1], [(a, b) => [a, 100 - b], 0], [(a, b) => [a, b], 1]].map(([at, back]) => {
  const [start, ...rest] = (back ? [...BENDS].reverse() : BENDS).map((p) => at(...p).map((v) => v.toFixed(2)).join(" "));
  return `${start}C${rest.join(" ")}`;
}).join("L") + "Z";
let shades = 0;
function shade(...steps) {
  const id = "shade" + ++shades;
  return [svg("linearGradient", { id, x1: 0, y1: 0, x2: 0, y2: 1 }, ...steps.map(([at, c, o = 1]) => svg("stop", { offset: at, "stop-color": c, "stop-opacity": o }))), `url(#${id})`];
}
const face = (...kids) => svg("svg", { class: "face", viewBox: "0 0 100 100", "aria-hidden": "true" }, ...kids);
/** With the same thin light at its edge as the icons of apps have: most above and below. */
function tile(top, low, ...kids) {
  const [g, fill] = shade([0, top], [1, low]), [g2, light] = shade([0, "#fff", .24], [.25, "#fff", .07], [.75, "#fff", .07], [1, "#fff", .24]);
  return face(g, g2, svg("path", { class: "ground", d: TILE, fill }), ...kids, svg("path", { d: TILE, fill: "none", stroke: light, "stroke-width": 1, transform: "translate(.5 .5) scale(.99)" }));
}
const DYES = ["#ff9230", "#30c759", "#ff4245", "#1a8dff", "#ffc800", "#a550e8", "#8e8e93", "#19b9e6", "#ff3b6b"];
const appsFace = () => { const n = tile("#ffffff", "#ececf0", ...DYES.map((fill, i) => svg("rect", { x: 18 + i % 3 * 23, y: 18 + Math.floor(i / 3) * 23, width: 18, height: 18, rx: 5.2, fill }))); n.classList.add("apps"); return n; };
const PAINTS = [["#4aa8ff", "#0a6fe0"], ["#7d8696", "#4b5262"], ["#ff9d57", "#e8601c"], ["#58cf7e", "#1f9a4c"], ["#b889f5", "#7a45d1"]];
function letter(name) {
  const [a, b] = PAINTS[[...name].reduce((n, c) => n + c.codePointAt(0), 0) % 5];
  return tile(a, b, svg("text", { class: "letter", x: 50, y: 68.5 }, ([...name.trim()][0] ?? "?").toUpperCase()));
}
/** Frosted glass, as large as a tile: darker inside, light gathers at the bottom and along the sides. With something in it, it is a little smaller. */
function binFace() {
  const [g1, wall] = shade([0, "#8b9099", .74], [.5, "#a2a5ad", .74], [.84, "#cdced3", .86], [1, "#e6e5e8", .95]), [g2, dark] = shade([0, "#25272e", .94], [.86, "#292b32", .94], [1, "#505156", .94]), [g3, hole] = shade([0, "#8a8d95", .9], [1, "#a3a5ac", .8]), [g4, white] = shade([0, "#ffffff"], [1, "#d3d8e0"]);
  const [g5, side] = shade([0, "#fff", .4], [.09, "#fff", 0], [.91, "#fff", 0], [1, "#fff", .4]); g5.setAttribute("x2", 1); g5.setAttribute("y2", 0);
  const body = "M5 12C5.500 19.500 14 20.500 22 20.500H78C86 20.500 94.500 19.500 95 12L84.500 91Q83.500 98.500 76 98.500H24Q16.500 98.500 15.500 91Z", ring = { x: 4, y: 3.5, width: 92, height: 16.5, rx: 15, ry: 8.25 };
  const n = face(g1, g2, g3, g4, g5, svg("g", { class: "tub" }, svg("rect", { ...ring, class: "hole", fill: hole })),
    svg("g", { class: "papers", stroke: "#aab2bf", "stroke-width": .8, "stroke-linejoin": "round", transform: "translate(-7.500 1.500) scale(1.150)" },
      ...["M24 24 21 13 29 5 40 8 45 17 42 26Z", "M55 26 53 12 63 5 75 9 78 18 73 25Z", "M35 28 34 13 42 3 54 2 63 11 62 27Z"].map((d) => svg("path", { d, fill: white })),
      svg("path", { d: "M42 3 46 13 34 13M46 13 57 16 63 11M46 13 44 26M29 5 32 14 24 24M63 5 66 15 78 18", fill: "none" })),
    svg("g", { class: "tub" }, svg("path", { class: "light", d: body, fill: wall }), svg("path", { class: "dark", d: body, fill: dark }), svg("path", { d: body, fill: side }), svg("rect", { ...ring, class: "lip", fill: "none", "stroke-width": 2.8 })));
  n.classList.add("tubs");
  return n;
}
function folderFace() {
  const [g1, back] = shade([0, "#4fb0ee"], [1, "#2f93dc"]), [g2, front] = shade([0, "#8fd3fb"], [.08, "#74c5f8"], [1, "#46a9ee"]);
  return face(g1, g2, svg("path", { d: "M3 24Q3 15 12 15H33Q37 15 40 18L43 21Q45 23 49 23H88Q97 23 97 32V60H3Z", fill: back }), svg("path", { d: "M3 41Q3 33 11 33H89Q97 33 97 41V77Q97 87 87 87H13Q3 87 3 77Z", fill: front }),
    svg("path", { d: "M4 40Q4.5 33.7 11 33.7H89Q95.5 33.7 96 40", fill: "none", stroke: "#fff", "stroke-opacity": .55, "stroke-width": 1.2 }));
}
const LONG = new Intl.DateTimeFormat("en-US", { weekday: "long", month: "long", day: "numeric" }), SHORT = new Intl.DateTimeFormat("en-US", { weekday: "short" });
const week = svg("text", { class: "week", x: 50, y: 27 }), day = svg("text", { class: "day", x: 49, y: 79 }), dateFace = tile("#ffffff", "#f1f1f4", week, day);
dateFace.classList.add("date");
let midnight = 0, today = "";
function tick() {
  const now = new Date();
  clearTimeout(midnight); midnight = 0;
  if (!document.hidden) midnight = setTimeout(tick, new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1) - now + 500);
  today = LONG.format(now); setText(week, SHORT.format(now)); setText(day, String(now.getDate()));
  items.get(DATE)?.el.setAttribute("aria-label", `Calendar, ${today}`);
}
document.addEventListener("visibilitychange", tick);

// ---------- icons ----------
// Each is there twice. The one for the row at rest is asked for in exactly the pixels it has on the screen and stands on whole ones: nothing
// shrinks it, so it is as sharp as the app drew it. The other one is as large as it gets under the pointer.
const grows = () => !!theme.settings().magnify && !reduced.matches;
const folderWide = (it) => (it.d.kind === "folder" ? 1.1 : 1); // a folder is a little wider than a tile
/** How a picture has to lie so that its tile is exactly as large as a tile of the dock: its width in tiles, and how far aside. A finished
 *  icon has its tile at 103 of 128; a picture without that shape is measured. Null when there is nothing to see. */
function fit(img) {
  const n = 128, c = Object.assign(document.createElement("canvas"), { width: n, height: n }), g = c.getContext("2d", { willReadFrequently: true });
  let a = null, k = AIR, dx = 0, dy = 0, seen = false, l = n, r = -1, t = n, b = -1;
  try { g.drawImage(img, 0, 0, n, n); a = g.getImageData(0, 0, n, n).data; } catch { /* a picture that may not be read is taken as finished */ }
  if (a) {
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) { const v = a[(y * n + x) * 4 + 3]; if (v > 24) seen = true; if (v > 110) { l = Math.min(l, x); r = Math.max(r, x); t = Math.min(t, y); b = y; } }
    if (!seen) return null;
    const side = Math.max(r - l + 1, b - t + 1) / n;
    // Smaller than a tile: a tile of clear glass, of which only the sign is solid. Unless the settings want no tiles at all.
    if (side > .8 || (side > 0 && side < .76 && theme.settings().icon_tiles === false)) { k = Math.min(1.6, 1 / side); dx = .5 - (l + r + 1) / 2 / n; dy = .5 - (t + b + 1) / 2 / n; }
    if (Math.abs(k / AIR - 1) < .02) { k = AIR; dx = dy = 0; } // finished: what is left is the error of measuring
  }
  return { k, dx, dy };
}
/** Lays a picture on its item. Magnified it is measured in tiles (em), at rest in pixels of the screen. Then its place is a transform:
 *  those are not rounded by the page, which counts in 64ths of a px. */
function place(img, { k, dx, dy }, css) {
  const dpr = devicePixelRatio, s = Math.round(G.s * dpr), n = sharp(css), at = (d) => Math.round((s - n) / 2 + d * n - .25) / dpr;
  for (const [key, v] of [["--k", k.toFixed(4)], ["--dx", (dx * k).toFixed(4)], ["--dy", (dy * k).toFixed(4)], ["--w", n / dpr + "px"], ["--at", `translate(${at(dx)}px, ${at(dy)}px)`]]) img.style.setProperty(key, v);
}
/** Loads the two pictures of an item and puts them on it. `at(css)`: the address for that width; `own()` is drawn when there is none.
 *  `now`: also until it is there. What was there before stays until the new one has come. */
function dressIcon(it, at, own, now) {
  const wide = folderWide(it), large = grows(), src = [at(G.s * AIR * wide), G.s, devicePixelRatio, large].join();
  if (it.src === src) return;
  it.src = src;
  // Windows may be too slow for the first answer, or the pack is still being searched: then the real icon comes into the same picture later on.
  const mine = () => it.src === src && items.get(it.id) === it;
  const put = (n, grown = null) => {
    if (it.face !== n) { it.face?.remove(); it.face = n; it.icon.prepend(n); }
    if (it.grown !== grown) { it.grown?.remove(); it.grown = grown; if (grown) it.icon.prepend(grown); }
    it.icon.classList.toggle("two", !!grown);
  };
  if (!it.face && now) put(own());
  const load = (css, kind, got, cors = true) => {
    const img = new Image(); img.alt = ""; img.draggable = false; img.decoding = "sync"; img.className = kind;
    if (cors) img.crossOrigin = "anonymous";       // or fit() may not read it
    img.onload = () => { if (!mine()) return; got(img); followIcon(img, mine); };
    img.onerror = () => {
      if (!mine()) return;
      if (kind === "grown") return;                // the one at rest is made larger then
      if (cors && !now) load(css, kind, got, false); else { put(own()); followIcon(img, mine, true); }
    };
    img.src = at(css);
  };
  const enlarge = (f) => { if (large) load(G.big * f.k, "grown", (img) => { place(img, f, G.s * f.k); if (it.face?.classList.contains("rest")) put(it.face, img); }); };
  load(G.s * AIR * wide, "rest", (img) => {
    let f = fit(img);
    if (!f) return put(own());
    f = { ...f, k: f.k * wide };
    const css = G.s * f.k;
    place(img, f, css);
    if (sharp(css) === sharp(G.s * AIR * wide)) { put(img); return enlarge(f); }
    // It fills more or less of its field than a finished icon: once more, in the size that it really gets.
    if (!it.face) put(img);
    load(css, "rest", (exact) => { place(exact, f, css); put(exact); enlarge(f); });
  });
}
function iconFor(it) {
  if (!G.dpr) return;                              // the size is not known yet: layout() comes back when it is
  if (it.id === APPS) dressIcon(it, (css) => packUrl("Launch Pad", sharp(css)), appsFace, true);
  else if (it.id === BIN) dressIcon(it, (css) => packUrl(bin?.items ? "Trash Full" : "Trash Empty", sharp(css)), binFace, true);
  else if (it.d.kind === "app" || it.d.kind === "folder" && !it.pile) {
    const folder = it.d.kind === "folder";
    dressIcon(it, folder ? (css) => folderIcon({ path: it.d.target, name: it.d.name }, css) : (css) => iconUrl(it.d.target, sharp(css)), folder ? folderFace : () => letter(it.d.name), folder);
  }
}
const isDownloads = (d) => /[\\/]downloads[\\/]?$/i.test(d.target) || d.name === "Downloads";
/** One of the newest files: a small sheet with its picture, that one twice as well. Its sizes are those of .photo in dock.css. */
function thumb(f) {
  const photo = PICTURE.includes(f.kind), inner = (s) => snap(s * .76) - 2 * snap(s * (photo ? .02 : .06)), icon = (css) => iconUrl(f.path, sharp(css));
  // A picture fills the sheet, so its longer side is larger than the sheet.
  const one = (kind, css) => { const n = photo ? picture(thumbUrl(f.path, sharp(css * 1.4)), icon(css), ic("file")) : picture(icon(css), ic(f.is_dir ? "folder" : "file")); n.className = kind; n.decoding = "sync"; return n; };
  return el("span", { class: `photo two${photo ? "" : " plain"}` }, one("rest", inner(G.s)), one("grown", inner(G.big)));
}
/** The newest files of the folders that are shown as a stack, looked up at most every 10 s. When that fails or it is empty, a plain folder stands there. */
async function lookAtFolders() {
  for (const it of view.folders.map((id) => items.get(id)).filter((x) => x && choice(SHOWS, x.d) === "stack" && performance.now() - (x.lookedAt ?? -1e9) >= 10000)) {
    it.lookedAt = performance.now();
    const files = await send("folder_items", { path: it.d.target, limit: 3 });
    if (!Array.isArray(files) || choice(SHOWS, it.d) !== "stack") continue;
    const key = files.map((f) => f.path + f.modified).join("|");
    if (it.key === key) continue;
    it.key = key; it.pile = files.length > 0; it.src = ""; it.face = it.grown = null; it.icon.classList.remove("two");
    it.icon.replaceChildren(...(it.pile ? [el("span", { class: "pile" }, ...files.slice(0, 3).reverse().map(thumb))] : [])); iconFor(it);
  }
}

const shelf = $("#shelf"), host = $("#items"), tip = $("#tip");
/** The true size: innerWidth is rounded, and a screen of 2560 at 1.5 is 1706.67 wide. */
function sizeUp() { const r = shelf.getBoundingClientRect(); G.W = r.width; G.H = r.height; }
sizeUp();

// ---------- theme and settings ----------
// Theme and settings. If they cannot be read, the dock still works with the defaults and keeps asking.
const DEFAULTS = { theme: "auto", skin: "glass", accent: "#3478f6", magnify: true, icon_size: 54, dock_date: true, dock_bin: true, pins: [] };
let dressed = null, dressing = false, mySettings = DEFAULTS, myLook = { accent: [0, 136, 255], bar_color: null, dark: matchMedia("(prefers-color-scheme: dark)").matches, scale: 1 };
const theme = { settings: () => dressed?.settings() ?? mySettings, look: () => dressed?.look() ?? myLook };
let ready = false;                                 // the first list is there
function undressed() {                             // what dress() would apply, from what we have
  const s = mySettings, m = /^#(..)(..)(..)$/.exec(s.accent);
  root.dataset.theme = s.theme === "auto" ? (myLook.dark ? "dark" : "light") : s.theme; root.dataset.skin = s.skin;
  root.style.setProperty("--tint-rgb", (m ? m.slice(1).map((h) => parseInt(h, 16)) : myLook.accent).join(" "));
}
async function dressUp() {
  if (dressed || dressing) return;
  dressing = true;
  try { dressed = await dress(); settled("dress"); if (ready) { restyle(); show(); refresh(); } }
  catch (e) { console.warn("dress", e); undressed(); later("dress", dressUp); }
  dressing = false;
}
const items = new Map();                           // id -> { id, d (DockItem), el, icon, x, tx, y, ty }
let view = { pinned: [], running: [], folders: [] }, finder = null, bin = null, first = true; // finder: its id; bin: { items, bytes }
const divider = { el: el("div", { class: "divider", hidden: true }), x: NaN, tx: 0 };
host.append(divider.el);

// ---------- items ----------
const owned = (id, name) => ({ id, name, target: "", kind: "own", pinned: false, windows: [] });
function make(d) {
  const icon = el("span", { class: "icon" }), node = el("button", { class: `item still ${d.kind}${first ? "" : " new"}`, type: "button", tabindex: "-1", "data-id": d.id }, icon, el("span", { class: "dot" }));
  const it = { id: d.id, d, el: node, icon, x: null, tx: 0, y: 0, ty: 0 };
  if (d.id === DATE) icon.append(dateFace);
  if (d.kind === "folder") node.setAttribute("aria-haspopup", "true");
  node.addEventListener("click", (e) => { if (e.detail === 0) act(it, e.ctrlKey); }); // keyboard and assistive tech; the mouse is handled below
  node.addEventListener("focus", () => { rove(it); if (node.matches(":focus-visible")) showTip(it); });
  node.addEventListener("blur", () => { if (!hover) hideTip(); });
  icon.addEventListener("animationend", () => node.classList.remove("new"));
  items.set(d.id, it);
  return it;
}
function sync(it, d) {
  it.d = d;
  const n = d.windows.length;
  it.el.classList.toggle("runs", n > 0);
  if (n) landed(it);
  label(it); iconFor(it);
}
function label(it) {
  const { d, unread = 0 } = it, n = d.windows.length;
  if (d.kind === "own") return it.el.setAttribute("aria-label", d.id === DATE ? `Calendar, ${today}` : d.name);
  it.el.setAttribute("aria-label", d.name + (d.windows.some((w) => w.focused) ? ", in front" : "") + (n > 1 ? `, ${n} windows` : n ? ", running" : "") + (it.opening ? ", opening" : "") + (unread ? `, ${unread} notification${unread === 1 ? "" : "s"}` : ""));
}

// ---------- unread: how many notifications an app has ----------
let notes = [];
const nameOf = (target) => target.toLowerCase().replace(/^shell:appsfolder\\/, "");
function badges() {
  const count = new Map();
  for (const n of notes) { const id = nameOf(n.app_id ?? ""); if (id) count.set(id, (count.get(id) ?? 0) + 1); }
  for (const it of items.values()) {
    if (it.d.kind !== "app") continue;
    let n = 0;
    for (const id of new Set([nameOf(it.d.target), ...it.d.windows.map((w) => nameOf(w.aumid ?? ""))])) n += count.get(id) ?? 0;
    if (n === (it.unread ?? 0)) continue;
    it.unread = n; label(it);
    if (!n) { it.badge?.remove(); it.badge = null; continue; }
    if (!it.badge) it.icon.append(it.badge = el("span", { class: "badge" }, el("b")));
    setText(it.badge.firstChild, n > 99 ? "99+" : String(n));
  }
}
const heard = (v) => { notes = v?.access === "allowed" && Array.isArray(v.items) ? v.items : []; badges(); };
const askNotes = async () => { try { heard(await call("notes")); settled("notes"); } catch (e) { console.warn("notes", e); later("notes", askNotes); } };

// ---------- the bin ----------
function showBin(b) {
  if (b) bin = b;
  const it = items.get(BIN), n = bin?.items ?? 0;
  if (!it) return;
  it.el.classList.toggle("full", n > 0); iconFor(it);
  it.el.setAttribute("aria-label", n ? `Trash, ${n.toLocaleString("en-US")} item${n === 1 ? "" : "s"}` : "Trash, empty");
}
const askBin = async () => { try { showBin(await call("bin_state")); settled("bin"); } catch (e) { console.warn("bin_state", e); if (items.has(BIN)) later("bin", askBin); } };

// One dock_items per 100 ms at most; an answer that a newer request or a drop has overtaken is ignored.
let timer = 0, askedAt = -1e9, seq = 0, stale = false, list = [];
function refresh() { timer ||= setTimeout(ask, Math.max(0, askedAt + 100 - performance.now())); }
async function ask() {
  clearTimeout(timer); timer = 0; askedAt = performance.now();
  const mine = ++seq;
  let got;
  try { got = await call("dock_items"); settled("items"); }
  catch (e) {
    console.warn("dock_items", e); later("items", ask);
    if (mine !== seq || ready) return;
    // Nothing drawn yet: the Finder and the dock's own tiles stand there until it works.
    got = [{ id: "finder", name: "Finder", target: "C:\\Windows\\explorer.exe", kind: "app", pinned: true, windows: [] }];
  }
  if (mine !== seq || !Array.isArray(got)) return;
  ready = true;
  if (drag) { stale = true; return; }
  list = got; show();
}
/** Puts `list` and the dock's own tiles on the dock. */
function show() {
  const s = theme.settings(), own = [owned(APPS, "Apps")];
  tick(); root.dataset.icons = s.icon_style ?? "default";
  if (s.dock_date !== false) own.push(owned(DATE, "Calendar"));
  if (s.dock_bin !== false) own.push(owned(BIN, "Trash"));
  const front = list.find((d) => d.kind === "app" && EXPLORER.test(d.target));
  if (front) front.name = "Finder";
  finder = front?.id ?? null;
  const all = [...own, ...list], keep = new Set(all.map((d) => d.id));
  for (const [id, it] of items) if (!keep.has(id)) drop(it);
  for (const d of all) sync(items.get(d.id) ?? make(d), d);
  if (keep.has(BIN)) bin ? showBin() : askBin();
  const others = list.filter((d) => d !== front), ids = (f) => others.filter(f).map((d) => d.id);
  view = { pinned: ids((d) => d.pinned && d.kind !== "folder"), running: ids((d) => !d.pinned), folders: ids((d) => d.pinned && d.kind === "folder") };
  layout(); badges();
  if (!host.querySelector('.item[tabindex="0"]')) rove(line()[0]);
  lookAtFolders();
  repop();
}
function drop(it) { if (hover === it) hover = null; if (tipFor === it) hideTip(); clearTimeout(it.opening); it.hop?.cancel(); it.el.remove(); items.delete(it.id); }
const line = (v = view) => [finder, APPS, DATE, ...v.pinned, ...v.running, ...v.folders, BIN].map((id) => items.get(id)).filter(Boolean);
/** The pins as Rust keeps them: Finder first. */
const order = (v) => [...(finder ? [finder] : []), ...v.pinned, ...v.folders];

// ---------- layout: rest positions only, the loop moves things there ----------
function layout(v = view) {
  const n = line(v).length, split = items.has(BIN) || v.folders.length > 0, large = grows();
  let want = clamp(theme.settings().icon_size || 54, 36, 72), s, pitch, cut, wide, pad;
  for (;; want -= 1) {                             // shrink until everything fits, the wave too, but never under 32 px
    const measure = () => { wide = n * pitch - (pitch - s) + cut + 2 * pad; };
    s = snap(want * SEEN); pitch = snap(want * PITCH); cut = split ? snap(want * CUT) : 0; pad = snap(want * PAD);
    measure();
    const most = G.W - 2 * EDGE - (large ? GROW * REACH * pitch : 0);
    if (wide <= most) break;
    if (want <= 32) { pitch = Math.floor((most - cut - 2 * pad - s) / (n - 1) * devicePixelRatio) / devicePixelRatio; measure(); break; } // then they move closer
  }
  if (G.s !== s || G.dpr !== devicePixelRatio || first) {
    G.dpr = devicePixelRatio; G.s = s; G.tile = want; G.pad = pad; G.big = snap(s * (1 + GROW)); G.plate = snap(want * HIGH); G.low = snap(want * LOW_PAD); G.over = G.plate - s - G.low; G.edge = snap(EDGE); G.round = Math.round(want * .42); G.cap = Math.ceil((G.round + 26) / 4) * 4;
    // The parts of the rim are multiples of 4 wide: whole pixels at every scale of Windows, or a seam shows between them.
    for (const [k, val] of [["--s", s + "px"], ["--big", G.big + "px"], ["--plate", G.plate + "px"], ["--under", G.low + "px"], ["--edge", G.edge + "px"], ["--one", 1 / G.dpr + "px"], ["--r", G.round + "px"], ["--cap", G.cap + "px"], ["--px", 1 / s + "em"]]) root.style.setProperty(k, val);
    for (const it of items.values()) { it.last = ""; if (it.pile) { it.key = ""; it.lookedAt = -1e9; } iconFor(it); }
    drawnAt = "";
  }
  G.pitch = pitch; G.top = snap(G.H - G.edge - G.low - G.s); // of the icons at rest
  if (large !== G.grows) { G.grows = large; for (const it of items.values()) iconFor(it); }
  let x = snap((G.W - wide) / 2);
  G.tL = x; x += pad;
  const place = (ids) => { for (const id of ids) { const it = items.get(id); if (!it) continue; it.tx = x + s / 2; it.x ??= it.tx; x += pitch; } };
  place([finder, APPS, DATE]); G.first = x + s / 2;
  place(v.pinned); G.zone = x;                     // an app dragged left of this point gets pinned
  place(v.running);
  divider.el.hidden = !split;
  if (split) { divider.tx = x + (cut - (pitch - s) - 1) / 2; if (Number.isNaN(divider.x)) divider.x = divider.tx; x += cut; }
  place([...v.folders, BIN]);
  G.tR = x - (pitch - s) + pad;
  if (first) { first = false; G.L = G.tL; G.R = G.tR; }
  line(v).reduce((prev, it) => { if (!it.el.isConnected || it.el.previousElementSibling !== prev) prev ? prev.after(it.el) : host.prepend(it.el); return it.el; }, null);
  placePlate(); marks(); slots(); kick();
}
// Where the windows of an app pour into: at most every 200 ms, and only when something is different.
let slotTimer = 0, slotsAt = -1e9, slotsSent = "";
function slots() { slotTimer ||= setTimeout(sendSlots, Math.max(0, slotsAt + 200 - performance.now())); }
async function sendSlots() {
  slotTimer = 0; slotsAt = performance.now();
  const y = G.top, all = line().filter((it) => it.d.kind === "app").map((it) => ({ hwnds: it.d.windows.map((w) => w.hwnd), x: it.tx - G.s / 2, y, w: G.s, h: G.s })), key = JSON.stringify(all);
  if (key === slotsSent) return;
  slotsSent = key;
  try { await call("dock_slots", { slots: all }); } catch { if (slotsSent === key) slotsSent = ""; } // the next change tries again
}

// ---------- the loop: numbers in, transforms out, no reads from the page ----------
let raf = 0, then = 0, q = 0, k = 0, tk = 0, p = 0; // k = strength of the magnification 0..1 (q: before easing), p = pointer x
let hover = null, away = false, drag = null, press = null;
const cos = (x) => { const r = REACH * G.pitch, d = x - p; return Math.abs(d) >= r ? 0 : (1 + Math.cos(Math.PI * d / r)) / 2; };
const scale = (x) => 1 + k * GROW * cos(x);
// How far a point moves aside: the integral of the growth between it and the pointer, so the point under the pointer stays put.
const shift = (x) => { const r = REACH * G.pitch, d = clamp(x - p, -r, r); return x + k * GROW / 2 * (d + r / Math.PI * Math.sin(Math.PI * d / r)); };

function kick() { if (!raf) { then = 0; shelf.classList.add("live"); raf = requestAnimationFrame(frame); } }
function frame(t) {
  const ms = Math.min(50, then ? t - then : 16), f = reduced.matches ? 1 : 1 - Math.exp(-ms / 50); then = t;
  let busy = false;
  const go = (a, b, eps = 0.2) => { if (Math.abs(b - a) < eps) return b; busy = true; return a + (b - a) * f; };
  if (q !== tk) { q = reduced.matches ? tk : clamp(q + Math.sign(tk - q) * ms / WAVE_MS, 0, 1); k = q * q * (3 - 2 * q); busy ||= q !== tk; }
  G.L = go(G.L, G.tL); G.R = go(G.R, G.tR);
  let tall = 1;
  for (const it of items.values()) {
    let s = 1, x;
    if (drag?.it === it) { x = it.x; }
    else { it.x = go(it.x, it.tx); it.y = go(it.y, it.ty); s = scale(it.x); x = shift(it.x); if (s > tall) tall = s; }
    // As large as at rest: the small picture, on whole pixels of the screen once it has arrived.
    const still = s === 1, stands = still && it.x === (drag?.it === it ? it.x : it.tx) && it.y === it.ty, l = x - G.s / 2;
    const move = stands ? `translate(${snap(l)}px,${snap(G.top + it.y)}px)` : `translate3d(${l.toFixed(2)}px,${(G.top + it.y).toFixed(2)}px,0)`, size = still ? "none" : `scale(${(s * G.s / G.big).toFixed(4)})`;
    if (it.last !== move + size) { it.last = move + size; it.el.classList.toggle("still", still); it.el.style.transform = move; it.icon.style.transform = size; }
  }
  if (!divider.el.hidden) { divider.x = go(divider.x, divider.tx); divider.el.style.transform = `translate3d(${snap(shift(divider.x))}px,0,0)`; }
  const l = shift(G.L), r = shift(G.R);
  movePlate(l, r);
  if (tipFor) moveTip();
  hot(l, r, tall);
  raf = busy ? requestAnimationFrame(frame) : 0;
  if (!raf && k === 0 && !drag) { shelf.classList.remove("live"); } // back to normal painting: sharp at rest
}

// Where the window takes the mouse: the dock with grown icons, 10 px on top, 6 px at the sides and down to the screen edge,
// the open sheet (of a fan each place), and the way between window pictures and the dock. While something is dragged, the whole window.
// A click outside arrives as "dismiss".
// With it goes the plate at rest, also while the dock is away: Rust looks for a window behind that. The rect above grows with the icons.
let sent = null, sentRest = "", height = 1;         // height = the largest icon in the last frame
function hot(l = shift(G.L), r = shift(G.R), tall = height) {
  const rects = [], rest = { x: G.tL, y: plateTop(), w: G.tR - G.tL, h: G.plate }, restKey = Object.values(rest).join();
  height = tall;
  if (!away) {
    const top = Math.floor(G.H - G.edge - G.low - Math.max(G.s + G.over, G.s * tall) - 10), x = Math.max(0, Math.floor(l) - 6);
    rects.push({ x, y: top, w: Math.min(G.W, Math.ceil(r) + 6) - x, h: G.H - top });
    if (pop?.parts) rects.push(...pop.parts);
    if (pop?.out) rects.push(pop.side);
    if (pop?.kind === "card") rects.push(bridge());
    if (drag) rects.push({ x: 0, y: 0, w: G.W, h: G.H });
  }
  if (sent && sentRest === restKey && sent.length === rects.length && rects.every((a, i) => { const b = sent[i]; return Math.abs(a.x - b.x) <= 1 && Math.abs(a.y - b.y) <= 1 && Math.abs(a.x + a.w - b.x - b.w) <= 1 && Math.abs(a.y + a.h - b.y - b.h) <= 1; })) return;
  sent = rects; sentRest = restKey;
  // A rect that is not taken back would keep the dock on the screen and swallow clicks: ask until it is.
  Promise.resolve(call("hot_rects", { rects, plate: rest })).then(() => settled("hot"), (e) => { console.warn("hot_rects", e); if (sent === rects) sent = null; later("hot", () => hot()); });
}
function bridge() { const { x, y, w, h } = pop.rect; return { x, y: y + h, w, h: Math.ceil(G.H - G.edge - G.plate - y - h) }; }

// ---------- name label ----------
let tipFor = null, tipHalf = 0;
const widths = new Map();                          // each label is measured once
const above = () => G.edge + G.low + (grows() ? Math.max(G.s + G.over, G.big) : G.s + G.over) + 10; // clear of grown icons
function showTip(it, text = it.d.name) {
  if (tipFor === it && tip.textContent === text) return;
  tipFor = it; setText(tip, text);
  if (!widths.has(text)) widths.set(text, tip.offsetWidth);
  tipHalf = widths.get(text) / 2; moveTip(); tip.classList.add("show");
}
function hideTip() { tipFor = null; tip.classList.remove("show"); }
function moveTip() {
  const it = tipFor, held = drag?.it === it, x = clamp(held ? it.x : shift(it.x), tipHalf + 8, G.W - tipHalf - 8);
  const y = G.H - G.edge - G.low - (held ? G.s - it.y : Math.max(G.s + G.over, G.s * (1 + GROW * tk))) - 8;
  tip.style.transform = `translate3d(${snap(x - tipHalf)}px,${snap(Math.max(32, y))}px,0) translateY(-100%)`;
}

// ---------- window pictures ----------
const MOST = 4, WIDE = 200, TALL = 150, LOW = 84, LOGO = 60; // LOGO: the icon in place of a picture, as in dock.css
const shapes = new Map();                          // hwnd -> width / height of its last picture, so a card opens in its final size
let owner = "", wins = new Map(), clock = 0, tall = 0, filling = false;
const room = () => clamp(Math.floor((G.W - 90) / (WIDE + 20)), 1, MOST);
const title = (n, s) => { setText(n, s); n.title = s; };
function winTile(w, it) {
  const name = el("span", { class: "cut name" }), frame = el("span", { class: "frame" }), t = { w, it, frame, name, busy: null, why: null };
  t.go = el("button", { class: "go", type: "button", onclick: () => { closePop(); send("window_action", { hwnd: t.w.hwnd, action: "focus" }); } }, frame, name);
  t.x = el("button", { class: "round s shut", type: "button", title: "Close", onclick: () => shutOne(t) }, ic("close"));
  t.node = el("div", { class: "win", onauxclick: (e) => { if (e.button === 1) shutOne(t); } }, t.go, t.x);
  return t;
}
async function shutOne(t) {
  try { await call("window_action", { hwnd: t.w.hwnd, action: "close" }); refresh(); }
  catch (e) { console.warn("close", e); title(t.name, "This window did not close."); t.failed = true; }
}
function blank(t, text) {
  if (t.why === text) return;
  t.why = text;
  t.frame.classList.add("group");
  t.frame.replaceChildren(picture(iconUrl(t.it.d.target, sharp(LOGO)), ic("open")), ...(text ? [el("span", { class: "cap" }, text)] : []));
}
function load(t) {
  if (t.w.minimized) { blank(t, "Minimized"); return Promise.resolve(); }
  if (!t.frame.firstChild) blank(t, "");           // the app's icon keeps the place of the first picture
  return t.busy ??= new Promise((done) => {
    const img = new Image(); img.alt = ""; img.draggable = false;
    img.onload = () => { t.why = null; t.frame.classList.remove("group"); t.frame.replaceChildren(img); shapes.set(t.w.hwnd, img.naturalWidth / Math.max(1, img.naturalHeight)); done(); };
    img.onerror = () => { blank(t, "No picture right now"); done(); };
    img.src = peekUrl(t.w.hwnd);
  }).then(() => { t.busy = null; if (wins.get(t.w.hwnd) === t) level(); });
}
/** All pictures of a card are equally high: as high as the tallest needs. */
function level() {
  const known = [...wins.keys()].map((h) => shapes.get(h)).filter(Boolean), h = known.length ? Math.round(clamp(Math.max(...known.map((r) => WIDE / r)), LOW, TALL)) : 112;
  if (h === tall) return;
  tall = h; body.style.setProperty("--tall", h + "px");
  if (pop?.kind === "card" && !filling) placePop();
}
/** Makes the tiles of an app and asks for their pictures. The promise ends when all have answered. */
function prepare(it) {
  if (owner !== it.id) { owner = it.id; wins = new Map(); }
  const some = it.d.windows.slice(0, room()), old = wins;
  wins = new Map(some.map((w) => {
    const t = old.get(w.hwnd) ?? winTile(w, it), text = w.title || it.d.name;
    t.w = w; t.it = it;
    if (!t.failed) title(t.name, text);
    t.go.setAttribute("aria-label", text + (w.minimized ? ", minimized" : "")); t.x.setAttribute("aria-label", `Close ${text}`);
    return [w.hwnd, t];
  }));
  level();
  return Promise.all([...wins.values()].map(load));
}
/** Fills the card; tiles that stay keep their picture. */
function fillCard(into, it) {
  filling = true; prepare(it); filling = false;    // whoever fills the card places it afterwards
  const more = it.d.windows.length - wins.size;
  into.style.setProperty("--tall", tall + "px");
  into.replaceChildren(...[...wins.values()].map((t) => t.node), ...(more > 0 ? [el("button", { class: "round go more", type: "button", "aria-label": `Show all ${it.d.windows.length} windows`, title: "Show All Windows", onclick: () => windowList(it) }, "+" + more)] : []));
}
const stopCard = () => { clearInterval(clock); clock = 0; };
let cardTimer = 0, wish = 0, leaving = 0, rising = false, lastX = 0, lastY = 0;
/** The mouse came to an icon. */
function greet(it, sure) {
  clearTimeout(cardTimer);
  const mine = ++wish;                             // a click or another icon meanwhile: this card is not wanted any more
  const runs = it.d.windows.length > 0;
  if (pop?.kind === "card") {
    if (pop.id === it.id) return;
    // On its way up to the card the mouse crosses other icons: they wait a moment. Sideways the next app takes over at once.
    if (!sure && (rising || !runs)) { cardTimer = setTimeout(() => { if (hover === it) greet(it, true); }, 160); return; }
    if (runs) return openCard(it);
    closePop();
  }
  showTip(it);
  if (!runs || pop) return;
  // The pictures are asked for a little earlier, so that the card opens with them.
  cardTimer = setTimeout(() => {
    const ready = prepare(it), late = new Promise((r) => setTimeout(r, 350));
    cardTimer = setTimeout(async () => { await Promise.race([ready, late]); if (mine === wish && hover === it && it.d.windows.length && !pop && !drag && !press && !away) openCard(it); }, 100);
  }, HOVER_MS - 100);
}
function openCard(it, held = false) {
  clearTimeout(cardTimer); clearTimeout(leaving); leaving = 0; hideTip();
  openPop({ kind: "card", label: `${it.d.name} windows`, id: it.id, x: it.tx, low: above(), held, key: JSON.stringify(it.d.windows), fill: (b) => fillCard(b, items.get(it.id) ?? it), closed: stopCard });
  stopCard();
  clock = setInterval(() => { if (!document.hidden) for (const t of wins.values()) load(t); }, 1000);
}
const inRect = (r, x, y) => x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
/** A card that came by hovering stays while the mouse is on it, on the dock or between the two. */
function mind(stay) {
  if (pop?.kind !== "card" || pop.held) return;
  if (stay) { clearTimeout(leaving); leaving = 0; } else leaving ||= setTimeout(() => { leaving = 0; if (pop?.kind === "card" && !pop.held) closePop(); }, 120);
}

// ---------- mouse ----------
// The point under the pointer never moves, so what is under it can be told from the rest positions.
const under = (x) => { let best = null, d = G.pitch / 2 + 3; for (const it of line()) { const e = Math.abs(it.tx - x); if (e < d) { d = e; best = it; } } return best; };
const onShelf = (x, y) => !away && x >= shift(G.L) && x <= shift(G.R) && y <= G.H && y >= G.H - G.edge - G.low - Math.max(G.s + G.over, G.s * (1 + GROW * k));
function rest() { wish++; tk = 0; hover?.el.classList.remove("hot"); hover = null; clearTimeout(cardTimer); hideTip(); kick(); }
function point(x, y) {
  const inside = onShelf(x, y) && !blocks() && !drag, it = inside ? under(x) : null;
  tk = inside && grows() ? 1 : 0;
  if (inside) { if (!hover) lookAtFolders(); p = x; }
  mind(inside || (pop?.kind === "card" && (inRect(pop.rect, x, y) || inRect(bridge(), x, y))));
  if (it !== hover) { hover?.el.classList.remove("hot"); hover = it; it?.el.classList.add("hot"); if (it) greet(it); else { clearTimeout(cardTimer); if (!drag) hideTip(); } }
  if (inside || k !== tk) kick();
}
const leave = () => { if (!drag) { rest(); mind(false); } };
root.addEventListener("mouseleave", leave);
addEventListener("blur", () => { if (!blocks()) leave(); });

addEventListener("pointermove", (e) => {
  sheet.classList.remove("unlit");
  if (drag && !(e.buttons & 1)) return cancel();       // the button came up where this page could not see it
  if (press && !e.buttons) letGo();
  if (press && !drag && press.button === 0 && press.it.d.kind !== "own" && press.it.id !== finder && Math.hypot(e.clientX - press.x, e.clientY - press.y) >= 6) lift(e);
  if (drag) return pull(e.clientX, e.clientY);
  rising = lastY - e.clientY > Math.abs(e.clientX - lastX) * .12; lastX = e.clientX; lastY = e.clientY;
  point(e.clientX, e.clientY);
});
let downAt = -1e9;
addEventListener("pointerdown", (e) => {
  downAt = performance.now();
  if (pop && onSheet(e.target)) return;
  const was = blocks() ? pop.id : null;
  if (was !== null) closePop();
  if (e.button > 1 || !onShelf(e.clientX, e.clientY)) return;
  point(e.clientX, e.clientY);
  const it = under(e.clientX);
  if (!it) return;
  clearTimeout(cardTimer);
  press = { it, x: e.clientX, y: e.clientY, button: e.button, was };
  it.el.classList.add("down");
  try { it.el.setPointerCapture(e.pointerId); } catch { /* the pointer is already gone */ }
});
addEventListener("pointerup", (e) => {
  if (drag) return land();
  const { it, button, was } = press ?? {};
  letGo();
  if (!it || !items.has(it.id) || !onShelf(e.clientX, e.clientY) || under(e.clientX) !== it) return;
  if (was === it.id && button === 0) return;       // the second click on an open sheet's icon only closes it
  act(it, button === 1 || e.ctrlKey);
  if (e.pointerType === "touch") leave();          // a finger does not hover
});
addEventListener("pointercancel", () => { drag ? cancel() : letGo(); });
addEventListener("mousedown", (e) => { if (e.button === 1) e.preventDefault(); }); // no autoscroll
addEventListener("dragstart", (e) => e.preventDefault());
addEventListener("contextmenu", (e) => {
  e.preventDefault();
  if (drag || (pop && onSheet(e.target)) || !onShelf(e.clientX, e.clientY)) return;
  const it = under(e.clientX); // null: beside the line or on it
  it && it.id !== APPS && it.id !== DATE ? menu(it) : plateMenu(e.clientX);
});
function letGo() { press?.it.el.classList.remove("down"); press = null; }

// ---------- drag ----------
const without = (v, id) => ({ pinned: v.pinned.filter((i) => i !== id), running: v.running.filter((i) => i !== id), folders: v.folders.filter((i) => i !== id) });
function lift(e) {
  const it = press.it, s = scale(it.x);
  closePop();
  drag = { it, before: view, off: (press.x - shift(it.x)) / s, y0: press.y, group: !it.d.pinned ? "running" : it.d.kind === "folder" ? "folders" : "pinned", out: false };
  letGo(); rest();
  it.x = shift(it.x); it.el.classList.add("dragging");
  try { it.el.setPointerCapture(e.pointerId); } catch { /* the pointer is already gone */ }
}
function pull(px, py) {
  const { it, group } = drag, id = it.id;
  it.x = clamp(px - drag.off, G.s / 2, G.W - G.s / 2); it.y = Math.min(6, py - drag.y0);
  drag.out = it.d.pinned && G.H - G.edge - G.plate - py > 90;
  const others = without(drag.before, id);
  let next = drag.before;
  const slot = (g, ids) => {                       // the slots stand still while the others move, so this cannot flicker
    const anchor = g === "folders" ? items.get(view.folders[0]).tx : G.first;
    const i = clamp(Math.round((it.x - anchor) / G.pitch), 0, ids.length);
    return [...ids.slice(0, i), id, ...ids.slice(i)];
  };
  if (drag.out) next = others;
  else if (group === "folders" && view.folders.length) next = { ...others, folders: slot("folders", others.folders) };
  else if (group === "pinned" || (group === "running" && it.x < G.zone)) next = { ...others, pinned: slot("pinned", others.pinned) };
  drag.out ? showTip(it, "Remove") : hideTip();
  if (JSON.stringify(next) !== JSON.stringify(view)) { view = next; layout(); } else kick();
  hot();
}
function settle() {
  const it = drag.it; it.el.classList.remove("dragging"); it.ty = 0; drag = null; hideTip(); kick(); hot();
  if (stale) { stale = false; refresh(); }
  return it;
}
function cancel() { view = drag.before; settle(); layout(); }
async function land() {
  const { before, out } = drag, now = view, it = settle(), ids = order(now), old = order(before);
  if (out) { seq++; puff(it.x, G.H - G.edge - G.low - G.s / 2 + it.y); drop(it); layout(); return unpin(it, old, it.x); }
  if (!it.d.pinned) {
    if (!now.pinned.includes(it.id)) return;
    seq++; await pinAt(it.d, ids);
  } else if (ids.join() !== old.join()) { seq++; await send("dock_reorder", { ids }); }
  else return;
  refresh();
}
/** Pinning adds at the end; the pin gets an id of its own then, and goes where d.id stands in `ids`. */
async function pinAt(d, ids) {
  try { await call("dock_pin", { target: d.target, name: d.name, kind: d.kind }); } catch (e) { note(why(e, "It was not added to the Dock."), G.W / 2); return; }
  const made = (await send("dock_items"))?.find((x) => x.pinned && x.target === d.target);
  // The new id may be one that a pin in `ids` had before it went.
  if (made) await send("dock_reorder", { ids: ids.filter((i) => i === d.id || i !== made.id).map((i) => (i === d.id ? made.id : i)) });
}
async function unpin(it, ids, x) {
  try { await call("dock_unpin", { id: it.id }); } catch (e) { refresh(); note(why(e, "It was not removed from the Dock."), x); return; }
  refresh();
  note("Removed from the Dock.", x, async () => { await pinAt(it.d, ids); refresh(); });
}
/** One plain line above the dock for 6 s, with a way back when there is one. */
function note(text, x, undo) {
  openPop({ kind: "note", label: text, x, low: above() + 34, fill: (b) => b.append(el("span", { class: "say" }, text), ...(undo ? [el("button", { class: "btn", type: "button", onclick: () => { closePop(); undo(); } }, "Undo")] : [])) });
  pop.timer = setTimeout(closePop, NOTE_MS);
}
/** Where something was thrown away: a few round clouds that grow and go. */
function puff(x, y) {
  if (reduced.matches) return;
  const box = el("div", { class: "puff" }, ...Array.from({ length: 7 }, () => el("i")));
  box.style.left = x + "px"; box.style.top = y + "px"; document.body.append(box);
  [...box.children].forEach((c, i) => {
    const a = i / 6 * 2 * Math.PI, d = i ? G.s * .24 : 0, at = (k, size) => `translate(${(Math.cos(a) * d * k).toFixed(1)}px,${(Math.sin(a) * d * k * .8).toFixed(1)}px) scale(${size})`;
    c.animate([{ transform: at(.4, .5), opacity: .95 }, { transform: at(1.1, 1.1), opacity: .8, offset: .35 }, { transform: at(1.9, .55), opacity: 0 }], { duration: 340, easing: "ease-out", fill: "forwards" });
  });
  setTimeout(() => box.remove(), 360);
}

// ---------- what a click does ----------
function act(it, fresh) {
  const { d } = it, n = d.windows.length, many = d.kind === "app" && !fresh && n > 1 && !(it.id === finder && theme.settings().finder !== false);
  clearTimeout(cardTimer); wish++;
  if (pop && pop.kind !== "note" && !many) closePop();
  if (it.id === APPS) return send("open_window", { name: "launchpad" });
  if (it.id === DATE) { hideTip(); return send("open_panel", { view: "today", x: Math.round(clamp(it.tx - 176, 8, Math.max(8, G.W - 360))) }); }
  if (it.id === BIN) return launch(it, "shell:RecycleBinFolder");
  if (d.kind === "folder") return stack(it);
  if (it.id === finder && theme.settings().finder !== false) return toFinder(it, fresh);
  if (fresh || !n) return launch(it);
  if (many) return openCard(it, true);             // which one? the card stays until something is chosen
  send("window_action", { hwnd: d.windows[0].hwnd, action: "toggle" });
}
/** As on the Mac: a click brings the Finder window that was used last, else it opens one. Windows of Explorer are in the list above the icon. */
async function toFinder(it, fresh) {
  const ours = it.d.windows.filter((w) => w.aumid === "MacIntoPc.Finder"), w = ours.find((x) => !x.minimized) ?? ours[0];
  if (w && !fresh) return send("window_action", { hwnd: w.hwnd, action: "focus" });
  opening(it);
  try { await call("finder_open", { path: null }); } catch (e) { landed(it, true); note(why(e, "The Finder did not open."), it.tx); }
}
async function launch(it, target = it.d.target) {
  if (it.d.kind === "app") opening(it);            // the icon answers at once, long before the program does
  try { await call("launch", { target }); } catch (e) { landed(it, true); note(why(e, `${it.d.name} did not open.`), it.tx); }
}
/** An app without a window is starting: its icon hops until the first one is there, 8 s at most. A second click does not begin anew. */
function opening(it) {
  hideTip();
  if (it.opening || it.d.windows.length) return;
  it.opening = setTimeout(() => landed(it), LAUNCH_MS);
  label(it); hop(it);
}
/** It moves `translate`, the magnification moves `transform`: both at once add up. Without motion the mark under it pulses. */
function hop(it) {
  it.hop?.cancel();
  const run = it.hop = reduced.matches ? it.el.querySelector(".dot").animate({ opacity: [0, 1, 0], easing: "ease-in-out" }, { duration: 2 * HOP_MS, iterations: LAUNCH_MS / HOP_MS / 2 })
    : it.icon.animate({ translate: ["0 0", `0 ${-HOP}px`, "0 0"], easing: ["cubic-bezier(.2,.65,.45,1)", "cubic-bezier(.55,0,.8,.35)"] }, { duration: HOP_MS, iterations: Math.floor(LAUNCH_MS / HOP_MS) });
  run.onfinish = run.oncancel = () => { if (it.hop === run) it.hop = null; };
}
/** Its window is there, or the time is over: it comes down from the hop it is in, not in the middle of it. failed: down at once. */
function landed(it, failed) {
  if (!it.opening) return;
  clearTimeout(it.opening); it.opening = null; label(it);
  const run = it.hop;
  if (!run) return;
  if (run.effect.target !== it.icon) return run.cancel();
  if (!failed) return run.effect.updateTiming({ iterations: run.effect.getComputedTiming().currentIteration + 1 });
  const at = getComputedStyle(it.icon).translate;
  run.cancel(); it.icon.animate({ translate: [at === "none" ? "0 0" : at, "0 0"] }, { duration: 90, easing: "ease-in" });
}
reduced.addEventListener("change", () => { for (const it of items.values()) if (it.opening) hop(it); });

// ---------- menus and stacks ----------
const near = () => G.edge + G.plate + 8;
function openMenu(o) { rest(); openPop({ low: near(), ...o }); }
const row = (text, fn, mark) => el("button", { class: "row go", type: "button", role: "menuitem", onclick: () => { closePop(true); fn(); } }, ...(mark ? [mark] : []), el("span", { class: "cut" }, text));
const rule = () => el("div", { class: "rule" });
/** A tick for the window in front, a diamond for a minimized one. */
function winRow(w, it) {
  const mark = w.focused ? el("span", { class: "mark" }, ic("check")) : w.minimized ? el("span", { class: "mark low" }) : null, text = w.title || it.d.name;
  const b = row(text, () => send("window_action", { hwnd: w.hwnd, action: "focus" }), mark);
  b.title = text; b.setAttribute("aria-label", text + (w.focused ? ", in front" : w.minimized ? ", minimized" : ""));
  return b;
}
/** The same for every window; when one refuses, the others still get their turn and the dock says so once. */
async function each(all, action, text) {
  let bad = null;
  for (const w of all) try { await call("window_action", { hwnd: w.hwnd, action }); } catch (e) { bad ??= e; }
  if (bad) note(why(bad, text), G.W / 2);
  refresh();
}
const shut = (all) => each(all, "close", "That window did not close.");
const hide = (all) => each(all.filter((w) => !w.minimized), "minimize", "That window could not be hidden.");
function windowList(it) {
  openMenu({ kind: "windows", label: `${it.d.name} windows`, id: it.id, x: it.tx, key: JSON.stringify(it.d.windows), fill: (b) => {
    const now = items.get(it.id) ?? it;
    b.classList.add("ticks");
    b.append(el("h2", { class: "cap cut" }, now.d.name), ...now.d.windows.map((w) => {
      const go = winRow(w, now); go.removeAttribute("role");
      return el("div", { class: "pair" }, go, el("button", { class: "round s bare", type: "button", "aria-label": `Close ${w.title || now.d.name}`, title: "Close", onclick: () => shut([w]) }, ic("close")));
    }));
  } });
}
const settings = (page) => () => send("open_window", { name: "settings", page });
const reveal = async (it) => { try { await call("reveal", { path: it.d.target }); } catch (e) { note(why(e, "That file is no longer there."), it.tx); } };
/** Windows, a new one, Options, and what goes for all its windows: the order and the words of the Mac. */
function menu(it) {
  if (it.id === BIN) return openMenu({ kind: "menu", label: "Trash", id: it.id, x: it.tx, fill: (b) => b.append(row("Open", () => launch(it, "shell:RecycleBinFolder"))) });
  const keep = () => it.d.pinned ? row("Remove from Dock", () => unpin(it, order(view), it.tx))
    : row("Keep in Dock", async () => { const { d } = it; try { await call("dock_pin", { target: d.target, name: d.name, kind: d.kind }); } catch (e) { note(why(e, "It was not added to the Dock."), it.tx); } refresh(); });
  openMenu({ kind: "menu", label: it.d.name, id: it.id, x: it.tx, key: JSON.stringify(it.d.windows), fill: (b) => {
    const { d } = it, all = d.windows, mine = it.id !== finder, file = /^([a-z]:[\\/]|\\\\)/i.test(d.target);
    b.classList.toggle("ticks", all.length > 0);
    if (all.length) b.append(...all.map((w) => winRow(w, it)), rule());
    if (d.kind === "folder") {
      const group = (label, kind, names, set) => {
        const now = choice(kind, d);
        return el("div", { role: "group", "aria-label": label }, el("div", { class: "cap topic", "aria-hidden": "true" }, label), ...kind.all.map((v, i) => {
          const n = row(names[i], () => set(v), now === v ? el("span", { class: "mark" }, ic("check")) : null);
          n.setAttribute("role", "menuitemradio"); n.setAttribute("aria-checked", String(now === v));
          return n;
        }));
      };
      b.classList.add("ticks");
      return b.append(group("Display as", SHOWS, ["Folder", "Stack"], (v) => showAs(it, v)), rule(), group("View content as", VIEWS, ["Fan", "Grid"], (v) => choose(VIEWS, d, v)), rule(), keep(), row("Show in Finder", () => reveal(it)), rule(), row(`Open \u201c${d.name}\u201d`, () => launch(it)));
    }
    if (d.target) {
      const open = row(!mine ? "New Finder Window" : all.length ? "New Window" : "Open", () => mine || theme.settings().finder === false ? launch(it) : toFinder(it, true));
      const face = row("Change Icon\u2026", settings("Icons")), more = mine ? options(keep(), ...(file ? [row("Show in Finder", () => reveal(it))] : []), face) : face;
      b.append(...(all.length || !mine ? [open, rule(), more] : [more, rule(), open]));
    }
    if (!all.length) return;
    if (d.target) b.append(rule());
    const away = all.every((w) => w.minimized);    // front window last, so that it ends in front
    b.append(row("Show All Windows", () => openCard(items.get(it.id) ?? it, true)), away ? row("Show", () => each([...all].reverse(), "focus", "That window did not come back.")) : row("Hide", () => hide(all)));
    if (mine) b.append(row("Quit", () => shut(all)));
  } });
}
function plateMenu(x) { openMenu({ kind: "menu", label: "Dock", id: "", x, fill: (b) => {
  // A folder that was taken off the dock comes back from here.
  if (![...items.values()].some((it) => it.d?.kind === "folder" && isDownloads(it.d))) b.append(row("Add Downloads", async () => {
    try { await call("dock_pin", { target: "shell:Downloads", name: "Downloads", kind: "folder" }); } catch (e) { note(why(e, "It was not added to the Dock."), G.W / 2); }
    refresh();
  }), rule());
  b.append(row("Dock Settings\u2026", settings("Desktop & Dock")));
} }); }

// ---------- a folder: as a fan or as a grid. The choice belongs to this Dock and is kept with its page. ----------
// The same goes for what stands in the Dock: the folder, or a stack of its newest files. The first of each list is what counts without a choice.
function choice(kind, d) { const v = chosen(kind)[d.target.toLowerCase()]; return kind.all.includes(v) ? v : kind.all[0]; }
function chosen({ key }) { try { return JSON.parse(localStorage.getItem(key)) ?? {}; } catch { return {}; } }
function choose(kind, d, v) { try { localStorage.setItem(kind.key, JSON.stringify({ ...chosen(kind), [d.target.toLowerCase()]: v })); } catch (e) { console.warn("folder", e); } }
function showAs(it, v) {
  choose(SHOWS, it.d, v);
  if (v === "folder" && it.pile) { it.pile = false; it.key = ""; it.icon.querySelector(".pile")?.remove(); it.src = ""; iconFor(it); }
  it.lookedAt = -1e9; lookAtFolders();
}
const ALL = 500;                                   // folder_items gives no more
let stackSeq = 0;
async function stack(it) {
  const mine = ++stackSeq, { target, name } = it.d, files = await send("folder_items", { path: target, limit: ALL });
  if (mine !== stackSeq || away || drag || !items.has(it.id)) return;
  const shut = () => { it.el.classList.remove("unfolded"); it.el.setAttribute("aria-expanded", "false"); }, whole = () => { closePop(true); launch(it); };
  if (files && choice(VIEWS, it.d) === "fan") fan(it, files, whole, shut);
  else openMenu({ kind: "stack", label: name, id: it.id, x: it.tx, closed: shut, fill: (b) => {
    // As tall as the window allows without scrolling: 48 px per row are padding and the two lines of the name.
    const some = files?.slice(0, 12) ?? [], lines = Math.ceil(some.length / 4), free = G.H - near() - 8 - 52;
    const high = clamp(Math.floor(free / Math.max(lines, 1)) - 48, 36, 64);
    b.style.setProperty("--th", high + "px");
    b.append(some.length ? el("div", { class: "grid" }, ...some.map((f) => cell(f, high))) : el("p", { class: "none" }, files ? "This folder is empty." : "This folder can\u2019t be opened."),
      el("div", { class: "whole" }, el("button", { class: "btn go", type: "button", onclick: whole }, "Open in Finder")));
  } });
  it.icon.append(it.shutter ??= shutter()); marks();
  it.el.classList.add("unfolded"); it.el.setAttribute("aria-expanded", "true");
}
/** What stands in the Dock while the folder is open: a tile of glass with an arrow down. */
const TILE_WHITE = .25;                            // of the white below, behind the arrow
function shutter() {
  const [g, fill] = shade([0, "#ffffff", .34], [1, "#ffffff", .14]);
  const n = face(g, svg("path", { d: TILE, fill, stroke: "#fff", "stroke-opacity": .26, "stroke-width": 1.2 }), svg("path", { class: "arrow", d: "M31 42.500 50 60.500 69 42.500" }));
  n.classList.add("shutter");
  return n;
}
const MORE = "M56 24 88 51 56 78V62C36 61 23 66 13 78 13 54 27 40 56 39Z"; // a bent arrow
function fan(it, files, whole, shut) {
  const p = plan({ tile: G.tile, room: G.H - G.edge - G.plate - 4, x: it.tx, wide: G.W, files: files.length }), b0 = box(p), more = files.length - p.shown;
  const words = more > 0 ? `${more.toLocaleString("en-US")}${files.length === ALL ? "+" : ""} More in Finder` : "Open in Finder";
  const short = shorten(getComputedStyle(body)), leaf = (i, ...kids) => {
    const at = p.places[i], n = el("div", { class: "leaf" }, ...kids);
    n.style.cssText = `left:${b0.x + at.x - p.size / 2}px;bottom:${-at.y - p.size / 2}px;transform:rotate(${at.lean.toFixed(2)}deg)`;
    return n;
  };
  const wide = () => [...body.querySelectorAll(".tag")].map((n) => n.offsetWidth);
  openMenu({ kind: "fan", label: it.d.name, id: it.id, x: it.tx, mid: b0.x, low: G.edge + G.plate, closed: shut, spots: (x, y) => spots(p, b0, wide(), x, y), fill: (b) => {
    b.style.cssText = `width:${b0.w}px;height:${b0.h}px;--leaf:${p.size}px`;
    b.classList.toggle("mirrored", p.turned);
    const all = files.slice(0, p.shown).map((f, i) => leaf(i, el("button", { class: "file go", type: "button", title: f.name, "aria-label": f.name, onclick: () => openFile(f) }, el("span", { class: "shot" }, shotOf(f, p.size)), el("span", { class: "tag" }, short(f.name))), look(f)));
    all.push(leaf(p.shown, el("button", { class: "file go", type: "button", onclick: whole }, el("span", { class: "disc" }, svg("svg", { viewBox: "0 0 100 100", "aria-hidden": "true" }, svg("path", { d: MORE }))), el("span", { class: "tag" }, words))));
    b.append(...all);
    if (!reduced.matches) rise(all, p.places);
  } });
}
const openFile = async (f) => { closePop(true); try { await call("launch", { target: f.path }); } catch (e) { note(why(e, "That file did not open."), G.W / 2); } };
const look = (f) => el("button", { class: "round s look", type: "button", "aria-label": `Preview ${f.name}`, title: "Quick Look", onclick: () => send("quicklook", { path: f.path }) }, ic("eye"));
/** css: the longest side it gets. */
function shotOf(f, css) {
  const icon = iconUrl(f.path, sharp(css)), photo = PICTURE.includes(f.kind), img = photo ? picture(thumbUrl(f.path, sharp(css)), icon, ic("file")) : picture(icon, ic(f.is_dir ? "folder" : "file"));
  if (photo) img.className = "thumb";
  return img;
}
function cell(f, high) {
  // A long last word breaks before its ending, not in the middle of it.
  const words = (/[^ ]{14,}$/.test(f.name) ? f.name.split(/(?=\.\w+$)/) : [f.name]).flatMap((t, i) => (i ? [el("wbr"), t] : [t]));
  return el("div", { class: "cell" }, el("button", { class: "file go", type: "button", title: f.name, onclick: () => openFile(f) }, el("span", { class: "shot" }, shotOf(f, high)), el("span", { class: "name" }, ...words)), look(f));
}
function repop() {                                 // the windows changed while something about them was open
  if (!pop?.key) return;
  const it = items.get(pop.id);
  if (!it || (pop.kind !== "menu" && !it.d.windows.length)) return closePop();
  const key = JSON.stringify(it.d.windows);
  if (pop.key === key) return;
  const side = inFly(), at = stops(side).indexOf(document.activeElement);
  pop.key = key; pop.x = it.tx;
  if (pop.kind !== "card") { body.replaceChildren(); fly.hidden = true; }
  pop.fill(body); placePop();
  if (at >= 0) (stops(side)[at] ?? stops(side).at(-1))?.focus();
}

// ---------- keyboard ----------
function rove(it) { for (const o of host.querySelectorAll('.item[tabindex="0"]')) if (o !== it.el) o.tabIndex = -1; it.el.tabIndex = 0; }
addEventListener("keydown", (e) => {
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -1, ArrowDown: 1, Home: -1e4, End: 1e4 }[e.key];
  if (e.key === " " && pop?.kind === "fan" && document.activeElement?.closest(".leaf")?.querySelector(".look")) { e.preventDefault(); return document.activeElement.closest(".leaf").querySelector(".look").click(); }
  if (e.key === "Escape") { if (drag) cancel(); else if (pop) closePop(true); else document.activeElement?.blur(); return; }
  if (blocks()) {
    const side = inFly();
    if (e.key === "ArrowRight" && !fly.hidden && document.activeElement === head()) { e.preventDefault(); return showFly(true, true); }
    if (e.key === "ArrowLeft" && side) { e.preventDefault(); return showFly(false, true); }
    const all = stops(side), at = all.indexOf(document.activeElement), last = all.length - 1, grid = pop.kind === "stack", up = pop.kind === "fan"; // the first file of a fan is the lowest
    if (step && !side && pop.out) showFly(false);
    if (!step || !all.length) return;
    e.preventDefault();
    let to = at + (up && /Up|Down/.test(e.key) ? -step : step);
    if (grid && at >= 0 && at < last && /Up|Down/.test(e.key)) to = Math.min(at + 4 * step, last);
    else if (grid && at === last && e.key === "ArrowUp") to = last - 1;
    else if (!grid && pop.kind !== "card" && /Left|Right/.test(e.key)) return;
    all[at < 0 ? 0 : clamp(to, 0, last)].focus();
    return;
  }
  const it = items.get(document.activeElement?.dataset?.id);
  if (!it || drag) return;
  if ((e.key === "F10" && e.shiftKey) || e.key === "ContextMenu") { e.preventDefault(); it.id === APPS || it.id === DATE ? plateMenu(it.tx) : menu(it); return; }
  if (step && !/Up|Down/.test(e.key)) { e.preventDefault(); const l = line(); l[clamp(l.indexOf(it) + step, 0, l.length - 1)].el.focus(); }
});

// ---------- events ----------
const dismiss = () => { if (pop?.kind !== "note") closePop(true); }; // a note keeps its six seconds
on("windows-changed", refresh);
on("bin-changed", showBin);
on("notes-changed", heard);
// Between two places of a fan the mouse is on the window below, and this page does not hear of it: nothing may stay lit then.
on("pointer-out", () => { sheet.classList.add("unlit"); if (!drag && !blocks()) leave(); });
on("dismiss", () => { if (drag) cancel(); else dismiss(); });
let frontHwnd = 0;
on("front-changed", (w) => {
  if (w && w.hwnd === frontHwnd) {                 // the same window with a new title: nothing to ask for, nothing to close
    for (const it of items.values()) for (const x of it.d.windows) if (x.hwnd === w.hwnd) x.title = w.title;
    return repop();
  }
  frontHwnd = w?.hwnd ?? 0;
  // Pressing the mouse on the dock can itself take the front away from an app; that must not close what the press just opened.
  if (w || performance.now() - downAt > 250) dismiss();
  refresh();
});
on("settings-changed", (s) => {
  if (!dressed) { mySettings = { ...DEFAULTS, ...s }; undressed(); dressUp(); }
  restyle();
  if (!drag && ready) show();
  refresh();
});
let shown = theme.look().wallpaper;              // counts up with every new picture; two grey ones share an accent
on("look-changed", (l) => {
  if (!dressed) { myLook = l; undressed(); dressUp(); }
  if (l.wallpaper === shown) return restyle();
  shown = l.wallpaper; wallpaper(true);
});
on("dock-show", (up) => {
  away = !up; shelf.classList.toggle("away", away); shelf.inert = away;
  if (away) { if (drag) cancel(); letGo(); closePop(); stackSeq++; leave(); } else refresh();
  sent = null; hot(); lens(true);
});
on("dock-behind", (yes) => { backed = yes; lens(true); });
addEventListener("resize", () => { if (drag) cancel(); closePop(); sizeUp(); layout(); });
document.fonts.load("500 13px Inter").catch(() => {}); // labels and names of files are measured before they are shown
await dressUp();
await ask();
wallpaper(); askNotes();

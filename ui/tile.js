// Two sheets on one page, each in its own window: the panel at the green window button (app/src/tile.rs), which only the pointer
// uses and which never has the keyboard, and the questions we ask (menus::ask). The app decides when they come and go.
import { call, iconUrl, keepDressing, live, on, packUrl, relight, samples, sharp } from "./bridge.js";
import { glass } from "./glass.js";
import { glyph } from "./icons.js";

const query = new URLSearchParams(location.search), sheet = document.getElementById("sheet");
const asks = live ? window.__TAURI__.webviewWindow.getCurrentWebviewWindow().label === "alert" : query.get("what") === "alert";
const pane = glass(sheet, { toned: relight, radius: asks ? 26 : 12, cover: asks ? .16 : .12 });
const el = (tag, props = {}, ...kids) => { const n = document.createElement(tag); for (const [k, v] of Object.entries(props)) if (k.startsWith("on")) n.addEventListener(k.slice(2), v); else if (v != null && v !== false) n.setAttribute(k, v); n.append(...kids); return n; };
const svg = (tag, props, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
const quiet = (name, args) => Promise.resolve(call(name, args)).catch((e) => console.warn(name, e));

let look = null;
const dressed = keepDressing().then((d) => { look = d; });
const asked = (q) => matchMedia(q).matches;
const options = () => {
  const s = look?.settings(), calm = asked("(prefers-reduced-transparency: reduce)") || asked("(prefers-contrast: more)") || asked("(forced-colors: active)");
  return { want: s?.theme ?? "auto", skin: calm ? "solid" : s?.skin ?? "glass", dark: look?.look()?.dark ?? true };
};
let shown = null;
for (const e of ["settings-changed", "look-changed"]) on(e, () => { if (shown) pane.restyle(options()); });
/** x, y: the sheet in its window. */
async function lay(o) {
  sheet.style.left = o.x + "px"; sheet.style.top = o.y + "px";
  await Promise.race([dressed, new Promise((r) => setTimeout(r, 500))]); // without the settings is better than not at all
  const g = o.glass;
  await pane.show(g ? g.url ?? `http://vt.localhost/backdrop?v=${g.v}` : null, g && { x: g.x - o.x, y: g.y - o.y, w: g.w, h: g.h }, options());
}
const away = () => { shown = null; sheet.classList.add("away"); };

// ---------- the panel at the green button ----------
/** A small screen; the dark parts are where windows go, [x, y, w, h] of 19 x 14, the first one the window itself. all: all are dark.
 *  "corners": from corner to corner, "halves": two screens side by side. */
const screen = (parts, size = [25, 20], all = false) => {
  const k = size[0] / 25, r = (x, y, w, h, rx, more) => svg("rect", { x, y, width: w, height: h, rx, ...more });
  return svg("svg", { viewBox: "0 0 25 20", width: size[0], height: size[1], "aria-hidden": "true" }, r(1, 1, 23, 18, 4, { fill: "none", stroke: "currentColor", "stroke-width": 1.3 / Math.min(1, k * 1.2) }),
    ...typeof parts === "string" ? [svg("path", parts === "halves" ? { d: "M12.5 1v18", stroke: "currentColor", "stroke-width": 1.3 / Math.min(1, k * 1.2) } : { d: "M4.4 11.2v4.4H10ZM20.6 8.8V4.4H15Z", fill: "currentColor", stroke: "currentColor", "stroke-width": .8, "stroke-linejoin": "round" })] : parts.map(([x, y, w, h], i) => r(2.9 + x, 2.9 + y, w, h, 1.6, { fill: "currentColor", opacity: i && !all ? .38 : 1 })));
};
const L = [0, 0, 9.1, 14.2], R = [10.1, 0, 9.1, 14.2], T = [0, 0, 19.2, 6.6], B = [0, 7.6, 19.2, 6.6];
const QUARTERS = [[0, 0, 9.1, 6.6], [10.1, 0, 9.1, 6.6], [0, 7.6, 9.1, 6.6], [10.1, 7.6, 9.1, 6.6]];
const MOVE = [["Left", "left-side", [L]], ["Right", "right-side", [R]], ["Top", "top-side", [T]], ["Bottom", "bottom-side", [B]]];
const FILL = [["Fill", "fill", [[0, 0, 19.2, 14.2]]], ["Left & Right", "left-right", [L, R]], ["Left & Quarters", "left-quarters", [L, QUARTERS[1], QUARTERS[3]]], ["Quarters", "quarters", QUARTERS, true]];
const SUB = 143;   // how far the second menu reaches out, as in app/src/tile.rs
const BESIDE = [["Entire Screen", "full-screen", "corners"], ["Left of Screen", "left-side", [L]], ["Right of Screen", "right-side", [R]]];

function panel() {
  const tell = (what) => () => { away(); quiet("tile_do", { what }); }; // what fails is said in the menu bar
  const signs = (list, kind) => el("div", { class: "signs " + kind }, ...list.map(([name, what, parts, all]) => el("button", { type: "button", tabindex: "-1", title: name, "aria-label": name, onclick: tell(what) }, screen(parts, undefined, all))));
  const line = (name, what, parts, more) => el("button", { type: "button", tabindex: "-1", onclick: what }, screen(parts, [14, 12]), name, ...(more ? [more] : []));
  const tip = svg("svg", { class: "tip", viewBox: "0 0 22 16", "aria-hidden": "true" },
    svg("radialGradient", { id: "fade", gradientUnits: "userSpaceOnUse", cx: 11, cy: 10, r: 9, gradientTransform: "translate(0 4.5) scale(1 .55)" }, svg("stop", { offset: .4 }), svg("stop", { offset: 1, "stop-opacity": 0 })), svg("path", { class: "ground foot", d: "M2 10h18v5H2Z", fill: "url(#fade)" }),
    svg("path", { class: "ground", d: "M0 10C4.5 10 6.6 6.8 8.4 3.2 9.4 1.2 10 0 11 0s1.6 1.2 2.6 3.2C15.4 6.8 17.5 10 22 10Z" }),
    svg("path", { class: "edge", d: "M0 10C4.5 10 6.6 6.8 8.4 3.2 9.4 1.2 10 .5 11 .5s1.6.7 2.6 2.7C15.4 6.8 17.5 10 22 10" }));
  // Shadow and dark outline of sheet and arrow as one shape, drawn only outside of it.
  const shape = [svg("path", { "clip-rule": "evenodd" }), svg("path", { class: "soft", filter: "url(#blur)" }), svg("path", { class: "outer" })], fall = svg("feOffset", { dy: 4 });
  const rim = svg("svg", { class: "around", viewBox: "0 0 240 192", "aria-hidden": "true" }, svg("clipPath", { id: "outside" }, shape[0]),
    svg("filter", { id: "blur", x: "-20%", y: "-20%", width: "140%", height: "140%" }, svg("feGaussianBlur", { in: "SourceAlpha", stdDeviation: 7 }), fall), shape[1], shape[2]);
  const point = (x, above) => {
    const d = `M12 0H${x - 11}c4.5 0 6.6-3.2 8.4-6.8 1-2 1.6-3.2 2.6-3.2s1.6 1.2 2.6 3.2c1.8 3.6 3.9 6.8 8.4 6.8H228a12 12 0 0 1 12 12v168a12 12 0 0 1-12 12H12a12 12 0 0 1-12-12V12A12 12 0 0 1 12 0Z`;
    shape.forEach((s, i) => s.setAttribute("d", i ? d : "M-50-50h340v292h-340Z" + d));
    fall.setAttribute("dy", above ? -4 : 4);   // with the arrow below, the drawing stands on its head
    tip.style.left = x + "px";
  };
  const full = line("Full Screen", tell("full-screen"), "halves", el("i", { class: "ic", "aria-hidden": "true" }, glyph("right")));
  const sub = el("div", { class: "sub", role: "group", "aria-label": "Full Screen" }, el("div", { class: "lines" }, ...BESIDE.map(([name, what, parts]) => line(name, tell(what), parts))));
  const body = el("div", { class: "cell tiles", role: "group", "aria-label": "Window size" }, rim, el("h2", { class: "move" }, "Move & Resize"), signs(MOVE, "a"), el("div", { class: "line", style: "top:78px" }), el("h2", { class: "fill" }, "Fill & Arrange"), signs(FILL, "b"),
    el("div", { class: "line", style: "top:157px" }), el("div", { class: "lines" }, full), tip);
  sheet.append(body, sub);
  // The glass is as large as the sheet, so the sheet grows over the second menu.
  const spread = (open) => {
    const left = open && shown?.left ? SUB : 0;
    sheet.style.width = 240 + (open ? SUB : 0) + "px"; sheet.style.height = (open ? 241 : 192) + "px";
    sheet.style.setProperty("--tip", left + (shown?.tip ?? 0) + "px");
    sheet.style.left = (shown?.x ?? 0) - left + "px"; body.style.left = left + "px"; sub.style.left = (shown?.left ? 0 : 236) + "px";
  };
  const fly = (open) => {
    if (sub.classList.contains("open") === open) return;
    sub.classList.toggle("open", open); sub.classList.toggle("cell", open); full.classList.toggle("open", open);
    spread(open);
    pane.restyle(options());
    quiet("tile_sub", { open });
  };
  full.addEventListener("pointerenter", () => fly(true));
  // The way from the line into its menu passes nothing else; any other part of the panel closes it.
  body.addEventListener("pointermove", (e) => { if (!full.contains(e.target)) fly(false); });
  const show = async (o) => {
    if (!o) return away();
    if (shown && o.v <= shown.v) return;
    shown = o;
    fly(false); spread(false);
    point(o.tip, o.above);
    sheet.classList.toggle("above", o.above);
    await lay(o);
    if (shown === o) sheet.classList.remove("away");
  };
  on("tile-changed", show).then(() => call("tile_state")).then((o) => { if (o) show(o); }).catch((e) => console.warn("tile_state", e));
}

// ---------- a question ----------
const CALM_MS = 500; // a click or a key that was meant for something else is no answer; the app looks at that as well
function questions() {
  let since = 0;
  const answer = (yes) => { if (shown && performance.now() - since >= CALM_MS) quiet("alert_answer", { id: shown.id, yes }); };
  const show = async (o) => {
    if (!o) return away();
    if (shown?.id === o.id) return;
    shown = o; since = performance.now();
    const px = sharp(64), bin = o.icon === "trash";
    const sign = el("img", { src: bin ? packUrl("Trash Full", px) : o.icon ? iconUrl(o.icon, px) : "logo.png", alt: "", draggable: "false" });
    if (bin) sign.addEventListener("error", () => { sign.src = iconUrl("shell:RecycleBinFolder", px); }, { once: true });   // no icon pack
    const yes = el("button", { type: "button", class: "main", onclick: () => answer(true) }, o.yes), no = el("button", { type: "button", onclick: () => answer(false) }, "Cancel");
    const body = el("div", { class: "cell ask", role: "alertdialog", "aria-modal": "true", "aria-labelledby": "title", "aria-describedby": "text" }, sign, el("h1", { id: "title" }, o.title), el("p", { id: "text" }, o.text), el("div", {}, no, yes));
    sheet.replaceChildren(sheet.querySelector(".glass"), body);
    if (yes.scrollWidth > yes.clientWidth) body.classList.add("long");
    quiet("alert_size", { h: body.offsetHeight });
    await lay(o);
    if (shown !== o) return;
    sheet.classList.remove("away");
    yes.focus({ focusVisible: false }); // as on the Mac: Enter is the blue button, Esc is Cancel
  };
  addEventListener("keydown", (e) => {
    if (e.key === "Escape") { e.preventDefault(); if (!e.repeat) answer(false); }
    else if (e.key === "Enter" || e.key === " ") { if (e.repeat) e.preventDefault(); }
    else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) { const b = [...sheet.querySelectorAll("button")]; b[b[0] === document.activeElement ? 1 : 0]?.focus({ focusVisible: true }); }
  });
  on("alert-changed", show).then(() => call("alert_state")).then((o) => { if (o) show(o); }).catch((e) => console.warn("alert_state", e));
}

if (!live) {
  const plain = (colour) => { const c = document.createElement("canvas"), x = c.getContext("2d"); c.width = c.height = 8; x.fillStyle = colour; x.fillRect(0, 0, 8, 8); return c.toDataURL("image/png"); };
  const url = query.get("behind") ? plain(query.get("behind")) : "/__wall.jpg";
  const place = { glass: { url, x: 0, y: 0, w: innerWidth, h: innerHeight } };
  samples.tile_state = () => ({ v: 1, ...place, x: +(query.get("x") ?? 30), y: query.has("above") ? 14 : 24, tip: +(query.get("tip") ?? 26.7), above: query.has("above"), left: query.has("left") });
  samples.tile_do = samples.tile_sub = samples.alert_size = samples.alert_answer = () => null;
  samples.alert_state = () => ({ id: 1, ...place, x: 40, y: 30, title: query.get("title") ?? "Do you want to empty the Trash?", text: query.get("text") ?? "Everything in it is deleted for good. This cannot be undone.", yes: query.get("yes") ?? "Empty Trash", icon: query.get("icon") ?? "trash" });
  document.body.style.background = `url("${url}") 0 0 / 100% 100%`;
}
addEventListener("contextmenu", (e) => e.preventDefault());
if (asks) questions(); else panel();

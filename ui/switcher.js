// The app switcher: one row of icons. The keys never come here, the app hears them (app/src/switcher.rs) and says what is
// chosen; this page draws that and tells it what the pointer does.
import { call, iconUrl, keepDressing, live, on, relight, sharp } from "./bridge.js";
import { glass } from "./glass.js";

if (!live) await import("./switcher/sample.js");
const $ = (id) => document.getElementById(id);
const sheet = $("sheet"), row = $("apps"), name = $("name");
const pane = glass(sheet, { toned: relight, radius: () => sheet.offsetHeight * .31 }); // as in switcher.css
const asked = (q) => matchMedia(q).matches;

let now = null, look = null, map = null, from = null, cells = [], turn = 0;
const dressed = keepDressing().then((d) => { look = d; });
const options = () => {
  const s = look?.settings(), calm = asked("(prefers-reduced-transparency: reduce)") || asked("(prefers-contrast: more)") || asked("(forced-colors: active)");
  return { want: s?.theme ?? "auto", skin: calm ? "solid" : s?.skin ?? "glass", dark: look?.look()?.dark ?? true };
};
on("look-changed", () => { if (now?.open) pane.restyle(options()); });
on("settings-changed", () => {
  for (const c of cells) c.dress(); // the icons may have another style now
  if (now?.open) pane.restyle(options());
});

function letter(app) {
  const b = document.createElement("b");
  b.textContent = [...app.name.trim()][0]?.toUpperCase() ?? "?";
  b.setAttribute("aria-hidden", "true");
  return b;
}
function cell(app, key) {
  const node = document.createElement("div");
  node.className = "app"; node.setAttribute("role", "option");
  const c = { key, node, img: null, src: null, dress() {
    const src = app.target ? iconUrl(app.target, sharp(now.icon)) : "";
    if (src === c.src) return;
    c.src = src; c.img = null;
    if (!src) return node.replaceChildren(letter(app));
    const img = c.img = new Image();
    img.alt = ""; img.draggable = false;
    img.onerror = () => { if (c.img === img) { c.img = null; node.replaceChildren(letter(app)); } };
    img.src = src;
    node.replaceChildren(img);
  } };
  c.dress();
  return c;
}

/** Cells of apps that were there stay as they are, so nothing flickers. */
function fill(apps) {
  const twins = new Map(), old = new Map(cells.map((c) => [c.key, c]));
  cells = apps.map((a) => {
    const id = a.target || a.name, n = twins.get(id) ?? 0, key = `${id}\n${n}`;
    twins.set(id, n + 1);
    const c = old.get(key) ?? cell(a, key);
    old.delete(key);
    c.node.setAttribute("aria-label", a.name);
    return c;
  });
  for (const c of old.values()) c.node.remove();
  cells.forEach((c, i) => { if (row.children[i] !== c.node) row.insertBefore(c.node, row.children[i] ?? null); });
}

function choose(at) {
  now.at = at;
  cells.forEach((c, i) => c.node.setAttribute("aria-selected", i === at));
  name.textContent = now.apps[at]?.name ?? "";
  cells[at]?.node.scrollIntoView({ block: "nearest", inline: "nearest" });
  under();
}
/** The name in the middle under its icon, but never over the round corners of the sheet. */
function under() {
  const c = cells[now?.at];
  if (!c) return;
  // A few px too many are a border or a rounding, no icon.
  row.classList.toggle("left", row.scrollLeft > 8);
  row.classList.toggle("right", row.scrollWidth - row.clientWidth - row.scrollLeft > 8);
  const w = name.offsetWidth, s = sheet.getBoundingClientRect(), edge = s.height * .31 / 2, b = c.node.getBoundingClientRect(), x = b.left - s.left + (b.width - w) / 2;
  name.style.transform = `translateX(${Math.round(Math.max(edge, Math.min(s.width - w - edge, x)))}px)`;
}
row.addEventListener("scroll", under);
// The width of a name is only known once its type is there: fetch it now, not with the first name.
document.fonts.addEventListener("loadingdone", under);
document.fonts.load("600 13px Inter").then(() => document.fonts.ready).then(under).catch((e) => console.warn("type", e));

/** The window stays as it is while the sheet in it gets narrower: what lies behind must not move with the sheet. */
function behind(g) {
  if (!g) return;
  map ??= { w: g.w, h: g.h };
  map.x = g.x - sheet.offsetLeft; map.y = g.y - sheet.offsetTop;
}

const soon = (p, ms) => Promise.race([p, new Promise((r) => setTimeout(r, ms))]);
async function show(s) {
  const opens = s.open && !now?.open;
  if (!s.open) { sheet.classList.add("away"); from = null; }
  const other = now && now.icon !== s.icon;
  now = s;
  for (const k of ["icon", "gap", "side", "over"]) sheet.style.setProperty(`--${k}`, s[k] + "px");
  if (other) for (const c of cells) c.dress(); // another size: sharp again
  fill(s.apps);
  if (!s.open) { ++turn; return; } // the icons may come before the sheet does
  if (opens) { from = map = null; row.scrollLeft = 0; }
  choose(s.at);
  behind(s.glass);
  if (!opens) return;
  // A sheet without its tone or an icon is better than a late one.
  const mine = ++turn, g = s.glass;
  await soon(dressed, 300);
  await Promise.all([
    pane.show(g ? g.url ?? `http://vt.localhost/backdrop?v=${g.v}` : null, map, options()),
    soon(Promise.allSettled(cells.map((c) => c.img?.decode())), 40),
  ]);
  if (mine === turn && now.open) sheet.classList.remove("away");
}

const told = (at, go) => Promise.resolve(call("switcher_pick", { at, go })).catch((e) => console.warn("switcher_pick", e));
const at = (e) => { const n = e.target.closest?.(".app"); return n ? cells.findIndex((c) => c.node === n) : -1; };
// The sheet comes up under a pointer that lies still, and the row moves under it: only a pointer that really moves chooses.
addEventListener("pointermove", (e) => {
  if (!now?.open) return;
  from ??= { x: e.screenX, y: e.screenY, moved: false };
  from.moved ||= Math.hypot(e.screenX - from.x, e.screenY - from.y) >= 3;
  if (!from.moved || (from.x === e.screenX && from.y === e.screenY)) return;
  from.x = e.screenX; from.y = e.screenY;
  const i = at(e);
  if (i < 0 || i === now.at) return;
  choose(i);
  told(i, false);
});
row.addEventListener("click", (e) => { const i = at(e); if (i >= 0 && now?.open) { choose(i); told(i, true); } });
row.addEventListener("wheel", (e) => { row.scrollLeft += e.deltaX || e.deltaY; }, { passive: true });
addEventListener("contextmenu", (e) => e.preventDefault());

let heard = false;
on("switcher-changed", (s) => { heard = true; show(s).catch((e) => console.error("switcher", e)); });
Promise.resolve(call("switcher_state")).then((s) => { if (s && !heard) return show(s); }).catch((e) => console.warn("switcher_state", e));

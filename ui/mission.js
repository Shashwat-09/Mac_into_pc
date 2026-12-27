// Mission Control: where every window goes, and everything that is written and clicked. The live pictures lie in a window
// under this page; they go where mission_place says.
import { call, on, live, iconUrl, keepDressing, sharp, wallUrl, wallpaperUrl } from "./bridge.js";
import { contrast } from "./glass.js";
import { glyph } from "./icons.js";
import { layout } from "./mission/layout.js";

const MOVE = 280;
/** The strip: how high it is, the pictures in it, and the room from one to the next. */
const STRIP = 170, HIGH = 90, MIDDLE = 97.5, NEXT = 32;
/** Around the windows: at the sides, under the strip, above the dock. */
const SIDE = 18, ABOVE = 30, BELOW = 14;
/** The name of a window: so far over its lower edge it begins, so far under it it ends (mission.css), and the air to what comes below. */
const OVER = 46, UNDER = 34, AIR = 4;

/** The same rule as `corner` in crates/vt-win/src/thumbs.rs, which cuts the picture. */
const corner = (w, h) => Math.min(10, Math.min(w, h) * .05);

// ---------- the page ----------
const $ = (id) => document.getElementById(id);
const stage = $("stage"), veil = $("veil"), desks = $("desks"), more = $("more"), shades = $("shades"), field = $("field"), low = $("low"), said = $("said");
let look = null, now = { open: false, windows: [] }, turn = 0, timer = 0, pulse = 0, chosen = null, typed = "", typedAt = 0;

const send = async (name, args) => { try { await call(name, args); return true; } catch (e) { console.warn(name, e); return false; } };
const close = (hwnd = null) => { if (now.open) send("mission_close", { hwnd }); };
const box = (e, s) => { e.style.cssText = `left:${s.x}px;top:${s.y}px;width:${s.w}px;height:${s.h}px;--r:${corner(s.w, s.h)}px`; };
const make = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
const icon = (w, size) => { const i = make("img"); i.alt = ""; i.draggable = false; i.dataset.size = size; i.src = iconUrl(w.target, sharp(size)); i.onerror = () => { i.style.visibility = "hidden"; }; return i; };
const label = (w) => w.title && w.title !== w.app_name ? `${w.title}, ${w.app_name}` : w.app_name || w.title;

function choose(e) {
  if (chosen === e) return;
  chosen?.classList.remove("on");
  chosen = e;
  chosen?.classList.add("on");
}
const button = (e) => e?.querySelector(".hit") ?? e;
const focus = (e) => { if (!e) return; button(e).focus({ focusVisible: true }); choose(e.dataset.hwnd ? e : null); };

/** `end`: here the dock begins, or the row of minimized windows. A name that would lie behind it moves up. */
function card(w, s, end) {
  const e = make("div", "win"), hit = make("button", "hit"), name = make("div", "name"), x = make("button", "x"), sign = make("i", "ic", glyph("close"));
  e.dataset.hwnd = w.hwnd; e.dataset.app = (w.app_name || w.title).toLowerCase();
  box(e, s);
  hit.type = x.type = "button"; hit.setAttribute("aria-label", label(w));
  name.style.top = `calc(100% - ${OVER + Math.max(0, s.y + s.h + UNDER + AIR - end)}px)`;
  name.setAttribute("aria-hidden", "true"); name.append(icon(w, 60), make("span", "tag", w.title || w.app_name));
  // By keyboard: Delete. A second stop of Tab for each window would only be in the way.
  x.tabIndex = -1; x.setAttribute("aria-label", `Close ${label(w)}`); x.title = "Close"; sign.setAttribute("aria-hidden", "true"); x.append(sign);
  hit.addEventListener("click", () => close(w.hwnd));
  x.addEventListener("click", () => shut(w));
  e.append(hit, name, x);
  return e;
}
const shut = (w) => send("window_action", { hwnd: w.hwnd, action: "close" }).then((ok) => { if (!ok) said.textContent = "That window did not close."; });
function small(w) {
  const e = make("button", "small");
  e.type = "button"; e.dataset.hwnd = w.hwnd; e.dataset.app = (w.app_name || w.title).toLowerCase(); e.setAttribute("aria-label", `${label(w)}, minimized`);
  e.append(icon(w, 44), make("span", "tag", w.title || w.app_name));
  e.addEventListener("click", () => close(w.hwnd));
  return e;
}

function show(state) {
  if ((state.turn ?? turn + 1) <= turn) return; // the event and the first question may both bring it
  turn = state.turn ?? turn + 1;
  const was = now;
  now = state;
  clearTimeout(timer); clearInterval(pulse);
  // The app takes a page that is silent for 3 s for dead, and closes it.
  if (state.open) pulse = setInterval(() => send("mission_state"), 1000);
  if (!state.open) {
    if (!was.open) return;
    stage.classList.add("gone"); stage.classList.remove("there");
    // Empty before the window goes, or the next opening would flash this picture.
    timer = setTimeout(empty, 130);
    return;
  }
  const keep = was.open ? chosen?.dataset.hwnd : null;
  stage.classList.remove("gone", "there");
  stage.hidden = false;

  const { area } = state, picture = strip(state);
  const open = state.windows.filter((w) => !w.minimized), away = state.windows.filter((w) => w.minimized);
  const most = Math.floor((area.w - 2 * SIDE + 14) / 58), row = away.length ? 44 + 20 : 0;
  low.hidden = !away.length;
  low.replaceChildren(...away.slice(0, most).map(small));
  const end = area.y + area.h - (row ? 44 + 12 : 0);
  low.style.cssText = `left:${area.x}px;width:${area.w}px;top:${end}px`;

  const top = STRIP + ABOVE, free = { x: area.x + SIDE, y: top, w: area.w - 2 * SIDE, h: area.y + area.h - row - BELOW - top };
  const { slots } = layout(open, free, state.screen), of = new Map(open.map((w) => [w.hwnd, w]));
  chosen = null;
  field.replaceChildren(...slots.map((s) => card(of.get(s.hwnd), s, end)));
  shades.replaceChildren(...slots.map((s) => { const i = make("i"); box(i, s); return i; }));
  shades.style.clipPath = without(slots, { x: 0, y: STRIP, w: innerWidth, h: innerHeight - STRIP });
  if (keep) choose(all().find((e) => e.dataset.hwnd === keep) ?? null);
  if (!was.open) said.textContent = `Mission Control, ${open.length || "no"} ${open.length === 1 ? "window" : "windows"}`;
  send("mission_place", { slots: [...slots, picture] }).then((ok) => { if (!ok) close(); });
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  timer = setTimeout(() => { stage.classList.add("there"); if (keep) focus(chosen); paint(turn); }, still ? 0 : MOVE - 60);
}
function empty() {
  stage.hidden = true; stage.classList.remove("gone", "there");
  for (const e of [field, low, desks, shades]) e.replaceChildren(); choose(null); fresh.clear(); said.textContent = "";
  document.activeElement?.blur?.();
}

// ---------- the strip with the desktops ----------
/** Everything of `whole` but these places, as a clip path. */
function without(places, whole) {
  const hole = ({ x, y, w, h }) => { const r = corner(w, h); return `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - h}a${r} ${r} 0 0 1 ${r} ${-r}z`; };
  return `path(evenodd, "M${whole.x} ${whole.y}h${whole.w}v${whole.h}h${-whole.w}z${places.map(hole).join("")}")`;
}
/** Builds it and says where the live picture of this desktop goes. */
function strip({ screen, windows, desks: list }) {
  list = list?.length ? list : [{ id: "", name: "Desktop 1", now: true, windows: [] }];
  const n = list.length, shape = screen.w / screen.h, w = Math.min(HIGH * shape, (screen.w - 2 * 60 - NEXT * (n - 1)) / n), h = w / shape;
  const left = (screen.w - n * w - NEXT * (n - 1)) / 2, places = list.map((_, i) => ({ hwnd: 0, x: left + i * (w + NEXT), y: MIDDLE - h / 2, w, h }));
  desks.replaceChildren(...list.map((d, i) => {
    const e = make("button", "desk"), view = make("span", "view");
    e.type = "button"; box(e, places[i]); e.setAttribute("aria-label", d.now ? `${d.name}, this desktop` : d.name);
    const g = make("img"); g.alt = ""; g.draggable = false; g.src = wallUrl(look?.look()?.wallpaper ?? 0); view.append(g);
    // The live picture has round corners, a desktop has none: there the still picture fills them.
    if (d.now) { e.setAttribute("aria-current", "true"); g.style.clipPath = without([{ x: 0, y: 0, w, h }], { x: 0, y: 0, w, h }); }
    // The windows on it, where they really are, the front one last.
    for (const m of (d.now ? windows.filter((x) => !x.minimized) : d.windows).toReversed()) {
      const c = make("canvas"); c.dataset.hwnd = m.hwnd;
      c.style.cssText = `left:${m.x / screen.w * 100}%;top:${m.y / screen.h * 100}%;width:${m.w / screen.w * 100}%;height:${m.h / screen.h * 100}%`;
      if (pictures.has(m.hwnd)) draw(c, pictures.get(m.hwnd));
      view.append(c);
    }
    e.append(view, make("span", "called", d.name));
    e.addEventListener("click", () => d.now ? close() : go(d.id));
    return e;
  }));
  const at = places[Math.max(0, list.findIndex((d) => d.now))];
  veil.style.clipPath = without([at], { x: 0, y: 0, w: screen.w, h: STRIP });
  colour();
  return at;
}
const go = (id) => { if (now.open) send("mission_desk", { id }).then((ok) => { if (!ok) said.textContent = "The desktop did not change."; }); };
more.addEventListener("click", () => go(null));

/** Small pictures of windows as they looked last, and those that were asked for since Mission Control has opened. */
const pictures = new Map(), fresh = new Set();
function draw(c, p) { c.width = p.width; c.height = p.height; c.getContext("2d").drawImage(p, 0, 0); }
/** One after the other: each program has to paint its window, and that takes a while. */
async function paint(mine) {
  const wanted = [...desks.querySelectorAll("canvas")].map((c) => +c.dataset.hwnd).reverse();
  for (const h of pictures.keys()) if (!wanted.includes(h)) { pictures.get(h).close(); pictures.delete(h); }
  for (const h of wanted) {
    if (mine !== turn || !now.open) return;
    if (fresh.has(h)) continue;
    fresh.add(h);
    try {
      const p = await createImageBitmap(new Blob([new Uint8Array(await call("mission_shot", { hwnd: h }))]), { resizeWidth: 260, resizeQuality: "high" });
      pictures.get(h)?.close(); pictures.set(h, p);
      for (const c of desks.querySelectorAll("canvas")) if (+c.dataset.hwnd === h) draw(c, p);
    } catch { /* it keeps its plain sheet */ }
  }
}

/** The ground of the strip: the wallpaper behind it, soft and lighter (in the dark theme darker), just so much that the names can be read. */
let wall = null, drawn = "", asks = 0;
async function colour() {
  const s = look?.settings(), l = look?.look(), light = document.documentElement.dataset.theme === "light", asked = (q) => matchMedia(q).matches;
  const plain = s?.skin === "solid" || asked("(prefers-reduced-transparency: reduce)") || asked("(prefers-contrast: more)") || asked("(forced-colors: active)");
  const key = [plain, light, l?.wallpaper, innerWidth, innerHeight].join();
  if (key === drawn) return;
  const mine = ++asks, x = veil.getContext("2d", { willReadFrequently: true });
  if (plain) { veil.width = veil.height = 1; drawn = key; return; }
  if (!wall || wall.of !== l?.wallpaper) {
    const i = new Image(); i.crossOrigin = "anonymous"; i.src = wallpaperUrl();
    try { await i.decode(); } catch (e) { return console.warn("the wallpaper", e); }
    if (mine !== asks) return;
    wall = { of: l?.wallpaper, i };
  }
  const { i } = wall, w = veil.width = Math.ceil(innerWidth / 6), h = veil.height = Math.ceil(STRIP / 6), k = Math.max(innerWidth / i.naturalWidth, innerHeight / i.naturalHeight) / 6;
  // Again and again: at its edges a soft picture is see-through.
  for (let n = 0; n < 6; n++) {
    x.filter = n ? "blur(10px)" : "none";
    x.drawImage(i, (w - i.naturalWidth * k) / 2, (innerHeight / 6 - i.naturalHeight * k) / 2, i.naturalWidth * k, i.naturalHeight * k);
  }
  x.filter = "none";
  const px = x.getImageData(0, 0, w, h).data, all = [];
  for (let p = 0; p < px.length; p += 4 * 7) all.push([px[p], px[p + 1], px[p + 2]]);
  const mid = [0, 1, 2].map((c) => all.reduce((a, p) => a + p[c], 0) / all.length), to = mid.map((v) => light ? v * .3 + 255 * .7 : v * .2), ink = light ? [21, 20, 26] : [255, 255, 255];
  let much = .46;
  while (much < 1 && all.some((p) => contrast(ink, p.map((v, c) => v + (to[c] - v) * much)) < 4.6)) much += .03;
  x.fillStyle = `rgb(${to.map(Math.round).join(" ")} / ${Math.min(1, much)})`; x.fillRect(0, 0, w, h);
  drawn = key;
}

// ---------- pointer and keys ----------
const all = () => [...field.children, ...low.children];
stage.addEventListener("pointermove", (e) => {
  const over = e.target.closest?.(".win, .small") ?? null;
  // A pointer that only rests on the ground does not take away what the keys have chosen.
  if (over ? over !== chosen : chosen && !chosen.contains(document.activeElement)) choose(over);
  if (over && !over.contains(document.activeElement)) document.activeElement?.blur?.();
});
stage.addEventListener("focusin", (e) => choose(e.target.closest(".win, .small")));
stage.addEventListener("click", (e) => { if (!e.target.closest("button")) close(); });
addEventListener("contextmenu", (e) => e.preventDefault());

/** The next one in this direction: near along the way counts once, to the side twice. */
function next(from, dx, dy) {
  const mid = (e) => { const r = button(e).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; };
  const [x, y] = mid(from);
  let best = null, least = Infinity;
  for (const e of [...all(), ...desks.children, more]) {
    if (e === from) continue;
    const [ex, ey] = mid(e), along = (ex - x) * dx + (ey - y) * dy, aside = Math.abs((ex - x) * dy) + Math.abs((ey - y) * dx);
    const far = along + 2 * aside;
    if (along > 4 && far < least) { best = e; least = far; }
  }
  return best;
}
function jump(key) {
  const t = Date.now(), list = all();
  typed = t - typedAt > 900 ? key : typed + key;
  typedAt = t;
  // The same letter again and again goes through all apps with it.
  const same = [...typed].every((c) => c === typed[0]), find = same ? typed[0] : typed, at = list.indexOf(chosen);
  const order = same ? [...list.slice(at + 1), ...list.slice(0, at + 1)] : list;
  focus(order.find((e) => e.dataset.app.startsWith(find)) ?? order.find((e) => e.dataset.app.split(/\s+/).some((w) => w.startsWith(find))));
}
addEventListener("keydown", (e) => {
  if (!now.open) return;
  const list = all(), way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  if (e.key === "Escape") { e.preventDefault(); return close(); }
  if (!stage.classList.contains("there")) return;
  if (way) {
    e.preventDefault();
    const from = chosen ?? document.activeElement?.closest?.(".desk, #more") ?? null;
    // The first key only shows where it begins: at the window that was in front.
    return focus(from ? next(from, ...way) : list.find((x) => x.dataset.hwnd === String(now.windows[0]?.hwnd)) ?? list[0]);
  }
  if (e.key === "Home" || e.key === "End") { e.preventDefault(); return focus(e.key === "Home" ? list[0] : list.at(-1)); }
  if (e.key === "Enter" && chosen && !chosen.contains(document.activeElement)) { e.preventDefault(); return close(+chosen.dataset.hwnd); }
  if (e.key === "Delete" || (e.key.toLowerCase() === "w" && e.ctrlKey)) {
    e.preventDefault();
    const w = now.windows.find((x) => String(x.hwnd) === chosen?.dataset.hwnd);
    if (w && !e.repeat) shut(w);
    return;
  }
  if (e.key.length === 1 && e.key !== " " && !e.ctrlKey && !e.altKey && !e.metaKey) jump(e.key.toLowerCase());
});

on("look-changed", () => { if (now.open) colour(); });
on("settings-changed", () => {
  if (now.open) colour();
  for (const w of now.windows) for (const e of all()) if (e.dataset.hwnd === String(w.hwnd)) { const i = e.querySelector("img"); i.src = iconUrl(w.target, sharp(+i.dataset.size)); }
});
if (!live) await import("./mission/sample.js");
keepDressing().then((d) => { look = d; if (now.open) colour(); });
// Listen before asking, or an opening in between is lost.
await on("mission-changed", show);
call("mission_state").then((s) => { if (s?.open) show(s); }).catch((e) => console.warn("mission_state", e));

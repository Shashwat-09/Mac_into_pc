// Mission Control: where every window goes, and everything that is written and clicked. The live pictures lie in a window
// under this page; they go where mission_place says.
import { call, on, live, iconUrl, keepDressing, sharp, wallUrl, wallpaperUrl } from "./bridge.js";
import { contrast } from "./glass.js";
import { layout, lower } from "./mission/layout.js";

/** The way in and out, and the way from one place to another in between: LENGTH and SHIFT in crates/vt-win/src/thumbs.rs. */
const MOVE = 280, SHIFT = 230;
/** The strip: how high it is with names only and with pictures (as STRIP in thumbs.rs), the pictures in it, and the room from one to the next. */
const SLIM = 34, STRIP = 170, HIGH = 90, MIDDLE = 97.5, NEXT = 32;
/** While there are only names the pictures wait so far above their place: nothing of them is seen. A name: its middle so far under its picture, and from one to the next. */
const UP = 150, CALLED = 12, APART = 12;
/** Around the windows: at the sides, under the strip (slim and high), above the dock. */
const SIDE = 18, UNDERSLIM = 24, ABOVE = 30, BELOW = 14;
/** The name of a window: so far over its lower edge it begins, so far under it it ends (mission.css), and the air to what comes below. */
const OVER = 46, UNDER = 34, AIR = 4;

/** The same rule as `corner` in crates/vt-win/src/thumbs.rs, which cuts the picture. */
const corner = (w, h) => Math.min(10, Math.min(w, h) * .05);
/** `ease` in thumbs.rs: frames and pictures run by the same clock and the same curve. */
const ease = (t) => 1 - (1 - t) ** 3;
const mix = (a, b, t) => a + (b - a) * t;
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

// ---------- the page ----------
const $ = (id) => document.getElementById(id);
const stage = $("stage"), top = $("strip"), veil = $("veil"), desks = $("desks"), more = $("more"), shades = $("shades"), field = $("field"), said = $("said");
let look = null, now = { open: false, windows: [] }, turn = 0, timer = 0, pulse = 0, chosen = null, typed = "", typedAt = 0;
/** Where everything is at this moment, by window; 0 is the small live desktop. `grown`: 0 only names, 1 pictures. `wide`: which of the two it is to be. */
let at = new Map(), grown = 0, wide = false, frame = 0, opened = 0, soon = 0, small = null;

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

function card(w) {
  const e = make("div", "win"), hit = make("button", "hit"), name = make("div", "name");
  e.dataset.hwnd = w.hwnd; e.dataset.app = (w.app_name || w.title).toLowerCase();
  hit.type = "button"; hit.setAttribute("aria-label", label(w));
  name.setAttribute("aria-hidden", "true"); name.append(icon(w, 60), make("span", "tag", w.title || w.app_name));
  hit.addEventListener("click", () => close(w.hwnd));
  e.append(hit, name);
  return e;
}
const shut = (w) => send("window_action", { hwnd: w.hwnd, action: "close" }).then((ok) => { if (!ok) said.textContent = "That window did not close."; });

function show(state) {
  if ((state.turn ?? turn + 1) <= turn) return; // the event and the first question may both bring it
  turn = state.turn ?? turn + 1;
  const first = !now.open;
  now = state;
  clearTimeout(timer); clearInterval(pulse);
  // The app takes a page that is silent for 3 s for dead, and closes it.
  if (state.open) pulse = setInterval(() => send("mission_state"), 1000);
  if (!state.open) {
    if (first) return;
    cancelAnimationFrame(frame); letGo();
    stage.classList.add("gone"); stage.classList.remove("there", "in");
    // The strip goes up as long as the windows fly. Empty before the page's window goes, or the next opening would flash this picture.
    timer = setTimeout(empty, still() ? 0 : MOVE + 10);
    return;
  }
  const keep = first ? null : chosen?.dataset.hwnd, desk = [...desks.children].indexOf(document.activeElement);
  if (first) { empty(); stage.hidden = false; opened = performance.now(); }
  letGo();
  chosen = null;
  small = strip(state);
  field.replaceChildren(...arrange(first ? 0 : SHIFT));
  if (keep) choose([...field.children].find((e) => e.dataset.hwnd === keep) ?? null);
  if (first) {
    said.textContent = `Mission Control, ${state.windows.length || "no"} ${state.windows.length === 1 ? "window" : "windows"}`;
    top.getBoundingClientRect(); // it begins above the screen
    stage.classList.add("in");
  }
  const ready = () => { stage.classList.add("there"); if (keep) focus(chosen); else desks.children[desk]?.focus({ focusVisible: true }); paint(turn); };
  if (stage.classList.contains("there")) ready(); else timer = setTimeout(ready, still() ? 0 : MOVE - 60);
}
function empty() {
  stage.hidden = true; stage.classList.remove("gone", "there", "in");
  for (const e of [field, desks, shades]) e.replaceChildren(); choose(null); fresh.clear(); said.textContent = "";
  clearTimeout(soon); at = new Map(); grown = soon = 0; wide = carried = false;
  document.activeElement?.blur?.();
}

// ---------- places and motion ----------
/** Says where everything goes, and moves the frames there while the app moves the pictures. Gives the cards, in the order for Tab. */
function arrange(length) {
  const { area, screen, windows } = now, free = (y) => ({ x: area.x + SIDE, y, w: area.w - 2 * SIDE, h: area.y + area.h - BELOW - y });
  // Both looks come from the same picture: no window changes its neighbours when the strip grows.
  let { slots } = layout(windows, free(SLIM + UNDERSLIM), screen);
  if (wide) slots = lower(slots, free(STRIP + ABOVE));
  const old = new Map([...field.children].map((e) => [+e.dataset.hwnd, e])), of = new Map(windows.map((w) => [w.hwnd, w]));
  const cards = slots.map((s) => old.get(s.hwnd) ?? card(of.get(s.hwnd)));
  shades.replaceChildren(...slots.map(() => make("i")));
  const to = [...slots, { ...small, y: small.y - (wide ? 0 : UP) }];
  send("mission_place", { slots: to.filter((s) => s.hwnd !== held?.hwnd) }).then((ok) => { if (!ok) close(); });
  const from = to.map((s) => at.get(s.hwnd) ?? s), was = grown, begin = performance.now();
  cancelAnimationFrame(frame);
  const step = () => {
    const t = !length || still() ? 1 : Math.min(1, (performance.now() - begin) / length), k = ease(t);
    grown = mix(was, +wide, k);
    at = new Map(to.map((s, i) => [s.hwnd, s.hwnd === held?.hwnd ? at.get(s.hwnd) : { hwnd: s.hwnd, x: mix(from[i].x, s.x, k), y: mix(from[i].y, s.y, k), w: mix(from[i].w, s.w, k), h: mix(from[i].h, s.h, k) }]));
    put(cards);
    frame = t < 1 ? requestAnimationFrame(step) : 0;
  };
  step();
  return cards;
}
/** Draws everything where it is now. */
function put(cards = [...field.children]) {
  const high = mix(SLIM, STRIP, grown), end = now.area.y + now.area.h, sharply = (v) => Math.round(v * devicePixelRatio) / devicePixelRatio;
  const places = cards.map((e) => at.get(+e.dataset.hwnd));
  cards.forEach((e, i) => {
    const s = places[i];
    box(e, s); box(shades.children[i], s);
    // Behind the dock nobody could read it: there the name moves up.
    e.querySelector(".name").style.top = `calc(100% - ${OVER + Math.max(0, s.y + s.h + UNDER + AIR - end)}px)`;
  });
  shades.style.clipPath = without(places, { x: 0, y: high, w: innerWidth, h: innerHeight - high });
  veil.style.clipPath = without([at.get(0)], { x: 0, y: 0, w: innerWidth, h: high });
  top.style.setProperty("--k", grown); top.style.setProperty("--high", `${high}px`);
  desks.style.transform = `translateY(${UP * (grown - 1)}px)`;
  for (const e of desks.children) { const n = e.lastChild; n.style.transform = `translate(${sharply(n.dx * (1 - grown))}px, ${sharply(n.dy * (1 - grown))}px)`; }
  more.style.visibility = grown ? "" : "hidden"; // and so no key reaches it
}
/** The names become pictures, and stay so until Mission Control closes. */
function grow() {
  if (!now.open || wide) return;
  const wait = opened + MOVE - performance.now(); // the windows are still on their way
  if (wait > 0 && !still()) { soon ||= setTimeout(() => { soon = 0; grow(); }, wait); return; }
  wide = true;
  arrange(SHIFT);
}

// ---------- the strip with the desktops ----------
/** Everything of `whole` but these places, as a clip path. */
function without(places, whole) {
  const hole = ({ x, y, w, h }) => { const r = corner(w, h); return `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - h}a${r} ${r} 0 0 1 ${r} ${-r}z`; };
  return `path(evenodd, "M${whole.x} ${whole.y}h${whole.w}v${whole.h}h${-whole.w}z${places.map(hole).join("")}")`;
}
/** Builds it and says where the live picture of this desktop goes once the strip has grown. */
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
    for (const m of (d.now ? windows : d.windows).toReversed()) {
      const c = make("canvas"); c.dataset.hwnd = m.hwnd;
      c.style.cssText = `left:${m.x / screen.w * 100}%;top:${m.y / screen.h * 100}%;width:${m.w / screen.w * 100}%;height:${m.h / screen.h * 100}%`;
      if (pictures.has(m.hwnd)) draw(c, pictures.get(m.hwnd));
      view.append(c);
    }
    e.append(view, make("span", "called", d.name));
    e.addEventListener("click", () => d.now ? close() : go(d.id));
    return e;
  }));
  // Without pictures the names stand close together, in the middle of the slim strip.
  const names = [...desks.children].map((e) => e.lastChild), wides = names.map((e) => e.offsetWidth);
  let x = (screen.w - wides.reduce((a, b) => a + b, 0) - APART * (n - 1)) / 2;
  names.forEach((e, i) => {
    const s = places[i], own = (w - wides[i]) / 2;
    e.style.left = `${own}px`; e.dx = x - s.x - own; e.dy = SLIM / 2 - (s.y + h + CALLED - UP);
    x += wides[i] + APART;
  });
  colour();
  return places[Math.max(0, list.findIndex((d) => d.now))];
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

/** The ground of the strip: the wallpaper behind it, soft and lighter (in the dark theme darker), just so much that the names can be read,
    the quieter ones too (QUIET as in mission.css). */
const QUIET = .8;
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
  while (much < 1 && all.some((p) => { const g = p.map((v, c) => mix(v, to[c], much)); return contrast(g.map((v, c) => mix(v, ink[c], QUIET)), g) < 4.5; })) much += .03;
  x.fillStyle = `rgb(${to.map(Math.round).join(" ")} / ${Math.min(1, much)})`; x.fillRect(0, 0, w, h);
  drawn = key;
}

// ---------- pointer and keys ----------
const all = () => [...field.children];
stage.addEventListener("pointermove", (e) => {
  if (press) return carry(e);
  if (e.clientY < SLIM && stage.classList.contains("there")) grow();
  const over = e.target.closest?.(".win") ?? null;
  // A pointer that only rests on the ground does not take away what the keys have chosen.
  if (over ? over !== chosen : chosen && !chosen.contains(document.activeElement)) choose(over);
  if (over && !over.contains(document.activeElement)) document.activeElement?.blur?.();
});
stage.addEventListener("focusin", (e) => { choose(e.target.closest(".win")); if (top.contains(e.target)) grow(); });
stage.addEventListener("click", (e) => { if (!e.target.closest("button")) close(); });
addEventListener("contextmenu", (e) => e.preventDefault());

/** A window under the pressed button, and the same once it is carried. `over`: the desktop below the pointer. */
let press = null, held = null, over = null, passing = Promise.resolve(), told = null, carried = false;
function letGo() {
  held?.card.classList.remove("held"); held?.still.remove(); over?.classList.remove("over"); stage.classList.remove("carry");
  press = held = over = told = null;
}
field.addEventListener("pointerdown", (e) => {
  const card = e.target.closest(".win"), s = card && at.get(+card.dataset.hwnd);
  // Windows lets us move our own windows only. One that could but fly back stays where it is.
  if (s && !e.button && now.windows.find((w) => w.hwnd === s.hwnd)?.ours) press = { hwnd: s.hwnd, card, x: e.clientX, y: e.clientY, fx: (e.clientX - s.x) / s.w, fy: (e.clientY - s.y) / s.h, w: s.w, h: s.h, id: e.pointerId };
});
/** The window follows the pointer; near the strip it gets as small as it is on the desktops there. */
function carry(e) {
  if (!held) {
    if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < 6) return;
    held = press; carried = true;
    held.card.querySelector(".hit").setPointerCapture(held.id);
    held.card.classList.add("held"); stage.classList.add("carry"); choose(held.card);
    // The live picture lies under the strip. Over it a still one stands in.
    held.still = make("canvas", "still"); held.card.prepend(held.still);
    if (pictures.has(held.hwnd)) draw(held.still, pictures.get(held.hwnd));
  }
  if (e.clientY < held.y - 6) grow();
  const { hwnd, fx, fy } = held, real = now.windows.find((w) => w.hwnd === hwnd), tiny = small.w / now.screen.w, k = Math.max(0, Math.min(1, (e.clientY - STRIP) / 120));
  const w = mix(real.w * tiny, held.w, k), h = mix(real.h * tiny, held.h, k), y = e.clientY - fy * h;
  at.set(hwnd, { hwnd, x: e.clientX - fx * w, y, w, h });
  held.still.hidden = y > mix(SLIM, STRIP, grown);
  const below = wide ? [...desks.children].find((d) => { const r = d.getBoundingClientRect(); return e.clientX >= r.x - 8 && e.clientX <= r.right + 8 && e.clientY >= r.y - 8 && e.clientY <= r.bottom + 24; }) ?? null : null;
  if (below !== over) { over?.classList.remove("over"); over = below; over?.classList.add("over"); }
  if (!frame) put();
  // One after the other: the app is told the newest place only.
  if (!told) passing = (async () => { while (held && told !== at.get(held.hwnd)) { told = at.get(held.hwnd); await send("mission_drag", { slot: told }); } told = null; })();
}
function drop(kept) {
  setTimeout(() => { carried = false; }); // also when Esc or another window ended the carrying before the button came up
  if (!held) { press = null; return; }
  const { hwnd } = held, d = kept && over ? now.desks[[...desks.children].indexOf(over)] : null, mine = turn;
  letGo();
  passing.then(async () => {
    if (d && !d.now) { if (await send("mission_move", { hwnd, id: d.id })) return; said.textContent = "Windows keeps that window on its desktop."; }
    if (now.open && mine === turn) arrange(SHIFT);
  });
}
stage.addEventListener("pointerdown", () => { carried = false; }, true); // the button may have come up where this page did not see it
stage.addEventListener("pointerup", () => drop(true));
stage.addEventListener("pointercancel", () => drop(false));
// The button that was let go after carrying is no click.
stage.addEventListener("click", (e) => { if (carried) e.stopPropagation(); }, true);

/** The next one in this direction: near along the way counts once, to the side twice. */
function next(from, dx, dy) {
  const mid = (e) => { const r = button(e).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; };
  const [x, y] = mid(from);
  let best = null, least = Infinity;
  for (const e of [...all(), ...desks.children, ...(wide ? [more] : [])]) {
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
    if (e.ctrlKey) { const l = now.desks ?? [], d = l[l.findIndex((x) => x.now) + way[0]]; if (way[0] && d && !e.repeat) go(d.id); return; }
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

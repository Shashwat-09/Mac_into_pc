// Choosing an area on the frozen screen. The window is see-through until the picture is there, and again before it closes.
// With the bar (Alt+Shift+5) also everything or a window, and an area can be moved and pulled before it is taken.
import { call, keepDressing, on, shotUrl } from "./bridge.js";

const $ = (id) => document.getElementById(id);
const stage = $("stage"), picture = $("picture"), area = $("area"), across = $("across"), down = $("down"), size = $("size"), hint = $("hint"), bar = $("bar"), menu = $("menu"), options = $("options"), take = $("take");
const TINY = 4; // real px: a click that shook a little is not an area

let now = null;   // the Overlay that is shown
let start = null; // where the drag began, in real px
let k = 1;        // real px in one css px
let way = "";     // with the bar: all, window or area
let chosen = null, held = null; // with the bar: the area in real px, and what the mouse holds of it
let spot = null;  // the window under the mouse

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
/** The real pixel under the mouse. The mouse may be on another monitor by now. */
const pixel = (e) => ({
  x: clamp(Math.floor(e.clientX * k + .01), 0, Math.round(now.w * k) - 1),
  y: clamp(Math.floor(e.clientY * k + .01), 0, Math.round(now.h * k) - 1),
});
/** Both pixels, and all between them. Drags in any direction. */
const between = (a, b) => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x) + 1, h: Math.abs(a.y - b.y) + 1 });

async function open(o) {
  if (!o) return empty();
  if (now?.v === o.v) return; // the event and the first question may both bring it
  now = o; start = null;
  picture.src = shotUrl("screen", o.v);
  try { await picture.decode(); } catch (e) { if (now === o) { console.warn("shot", e); finish(null); } return; }
  if (now !== o) return;
  k = picture.naturalWidth / o.w;
  stage.style.setProperty("--k", k);
  shutMenu(); bar.hidden = !o.bar; bar.style.translate = "";
  if (o.bar) choose(WAYS.includes(kept.way) ? kept.way : "all"); else { way = ""; delete stage.dataset.way; rest(); }
  across.hidden = down.hidden = true; // until the mouse says where it is
  stage.hidden = false;
  await painted();
  // Until the app hears this it takes the page for dead, and closes the window after a few seconds.
  if (now === o) send("shot_shown");
}
function empty() {
  now = start = chosen = held = spot = null;
  shutMenu();
  stage.hidden = true;
  picture.removeAttribute("src");
}

/** No area yet, or no longer. */
function rest() {
  start = null;
  area.className = "";
  area.style.cssText = "";
  size.hidden = true; hint.hidden = !!way;
}
function hair(p) {
  across.hidden = down.hidden = false;
  across.style.transform = `translateY(${p.y / k}px)`;
  down.style.transform = `translateX(${p.x / k}px)`;
}
function draw(r) {
  area.classList.add("on");
  area.style.cssText = `width:${r.w / k}px;height:${r.h / k}px;transform:translate(${r.x / k}px,${r.y / k}px)`;
  across.hidden = down.hidden = hint.hidden = true;
  size.hidden = false;
  size.textContent = `${r.w} \u00d7 ${r.h}`;
  // Under the lower right corner; inside the area when there is no room below it.
  const right = (r.x + r.w) / k, below = (r.y + r.h) / k + 8, h = size.offsetHeight;
  const x = clamp(right - size.offsetWidth, 8, now.w - size.offsetWidth - 8), y = below + h + 8 > now.h ? below - h - 16 : below;
  size.style.transform = `translate(${x}px,${Math.max(8, y)}px)`;
}

// A hidden page gets no frames: never wait for them alone.
const painted = () => new Promise((done) => { requestAnimationFrame(() => requestAnimationFrame(done)); setTimeout(done, 80); });

/** r: real px, or null to give up. The page is empty before the window goes, or the next opening would flash this picture. */
async function finish(r) {
  if (!now) return;
  const copy = now.copy || (now.bar && kept.to === "copy"), wait = now.bar ? kept.wait : 0, css = r && { x: r.x / k, y: r.y / k, w: r.w / k, h: r.h / k };
  empty();
  await painted();
  if (!await send("shot_take", { area: css, copy, wait })) send("close_me");
}
/** True when it worked. Never fails. */
async function send(name, args) {
  try { await call(name, args); return true; } catch (e) { console.warn(name, e); return false; }
}
/** Esc or right click, at any time. The second time, or when there is nothing to show, the window itself is asked to go:
 *  whoever still sees it wants it gone. */
function stop() {
  if (now) return finish(null);
  send("shot_take", { area: null, copy: false });
  send("close_me");
}

// ---------- the bar ----------
const WAYS = ["all", "window", "area"], KEY = "shot-bar", WAITS = [0, 5, 10];
/** What was chosen the last time: the way, where it goes to, how long to wait, the area in parts of the screen. */
const kept = { way: "all", to: "file", wait: 0, part: [.25, .25, .5, .5], ...(() => { try { return JSON.parse(localStorage.getItem(KEY)); } catch { return null; } })() };
if (!WAITS.includes(kept.wait)) kept.wait = 0;
const keep = (more) => { Object.assign(kept, more); try { localStorage.setItem(KEY, JSON.stringify(kept)); } catch (e) { console.warn("shot", e); } };
const all = () => ({ x: 0, y: 0, w: Math.round(now.w * k), h: Math.round(now.h * k) });
function choose(w) {
  way = stage.dataset.way = w; keep({ way });
  for (const b of bar.querySelectorAll(".way")) b.setAttribute("aria-pressed", String(b.dataset.way === w));
  across.hidden = down.hidden = true; spot = held = null; stage.style.cursor = "";
  rest(); take.disabled = w === "window";
  if (w !== "area") return;
  const a = all(), [x, y, wide, high] = Array.isArray(kept.part) && kept.part.length === 4 && kept.part.every((v) => v >= 0 && v <= 1) ? kept.part : [.25, .25, .5, .5];
  show({ x: Math.round(x * a.w), y: Math.round(y * a.h), w: Math.round(wide * a.w), h: Math.round(high * a.h) });
}
/** The area that waits to be taken, never over the edge of the screen. */
function show(r) {
  const a = all(), w = clamp(r.w, TINY + 1, a.w), h = clamp(r.h, TINY + 1, a.h);
  chosen = { x: clamp(r.x, 0, a.w - w), y: clamp(r.y, 0, a.h - h), w, h };
  draw(chosen); area.classList.add("held");
}
/** What of the area lies under a point: left (-1) or right (1) side, upper (-1) or lower (1) side, 0 and 0 for its inside. Null: nothing. */
function grip(p) {
  const { x, y, w, h } = chosen, d = 8 * k;
  if (p.x < x - d || p.x > x + w + d || p.y < y - d || p.y > y + h + d) return null;
  const side = (v, a, b) => (Math.abs(v - b) <= d ? 1 : Math.abs(v - a) <= d ? -1 : 0);
  return [side(p.x, x, x + w), side(p.y, y, y + h)];
}
const cursorOf = (g) => (!g ? "crosshair" : !g[0] && !g[1] ? "move" : !g[0] ? "ns-resize" : !g[1] ? "ew-resize" : g[0] === g[1] ? "nwse-resize" : "nesw-resize");
function pullTo(p) {
  const { grip: g, from: r, at } = held, dx = p.x - at.x, dy = p.y - at.y;
  if (!g) return show(between(at, p));
  if (!g[0] && !g[1]) return show({ ...r, x: r.x + dx, y: r.y + dy });
  const a = all(), pull = (side, start, len, by, end) => {
    let low = start, high = start + len;
    if (side < 0) low = clamp(low + by, 0, high - TINY - 1); if (side > 0) high = clamp(high + by, low + TINY + 1, end);
    return [low, high - low];
  };
  const [x, w] = pull(g[0], r.x, r.w, dx, a.w), [y, h] = pull(g[1], r.y, r.h, dy, a.h);
  show({ x, y, w, h });
}
const store = () => { const a = all(), r = chosen; keep({ part: [r.x / a.w, r.y / a.h, r.w / a.w, r.h / a.h] }); };
/** The window in front under the mouse gets a trace of the accent. */
function pick(e) {
  spot = now.windows.find((w) => e.clientX >= w.x && e.clientX < w.x + w.w && e.clientY >= w.y && e.clientY < w.y + w.h) ?? null;
  take.disabled = !spot;
  if (!spot) return rest();
  area.className = "pick"; area.style.cssText = `width:${spot.w}px;height:${spot.h}px;transform:translate(${spot.x}px,${spot.y}px)`;
}
const pixels = (w) => { const x = Math.round(w.x * k), y = Math.round(w.y * k); return { x, y, w: Math.round((w.x + w.w) * k) - x, h: Math.round((w.y + w.h) * k) - y }; };
function takeIt() {
  if (!ready()) return; // the overlay is going already
  if (way === "all") finish(all()); else if (way === "area" && chosen) { store(); finish(chosen); } else if (way === "window" && spot) finish(pixels(spot));
}
for (const b of bar.querySelectorAll(".way")) b.addEventListener("click", () => { if (ready()) choose(b.dataset.way); });
// Mac_into_pc takes pictures only. Films are made by the Snipping Tool, which every Windows 11 has; it asks for the area itself.
for (const b of bar.querySelectorAll(".film")) b.addEventListener("click", async () => { if (!ready()) return; await finish(null); send("launch", { target: "ms-screenclip:?type=recording" }); });
$("stop").addEventListener("click", () => stop());
take.addEventListener("click", takeIt);

function shutMenu(back) { if (menu.hidden) return; menu.hidden = true; options.setAttribute("aria-expanded", "false"); if (back) options.focus(); }
function openMenu(key) {
  const group = (words, name, list) => {
    const h = document.createElement("h2"), box = document.createElement("div");
    h.textContent = words; h.setAttribute("aria-hidden", "true"); box.setAttribute("role", "group"); box.setAttribute("aria-label", words);
    box.append(h, ...list.map(([v, text]) => {
      const b = document.createElement("button"); b.type = "button"; b.tabIndex = -1; b.textContent = text;
      b.setAttribute("role", "menuitemradio"); b.setAttribute("aria-checked", String(kept[name] === v));
      b.addEventListener("click", () => { keep({ [name]: v }); shutMenu(true); });
      return b;
    }));
    return box;
  };
  menu.replaceChildren(group("Save to", "to", [["file", "Screenshots"], ["copy", "Clipboard"]]), document.createElement("hr"), group("Timer", "wait", [[0, "None"], [5, "5 Seconds"], [10, "10 Seconds"]]));
  menu.hidden = false; options.setAttribute("aria-expanded", "true");
  const b = bar.getBoundingClientRect(), o = options.getBoundingClientRect(), high = menu.offsetHeight;
  menu.style.left = clamp(o.left, 8, now.w - menu.offsetWidth - 8) + "px";
  menu.style.top = (b.top - high - 8 >= 8 ? b.top - high - 8 : b.bottom + 8) + "px";
  if (key) menu.querySelector("button").focus();
}
options.addEventListener("click", (e) => { menu.hidden ? openMenu(e.detail === 0) : shutMenu(); });
// The bar itself can be put somewhere else, when it stands in the way.
let moved = null;
bar.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || e.target.closest("button")) return;
  const [x = 0, y = 0] = bar.style.translate.split(" ").map((v) => parseFloat(v) || 0), b = bar.getBoundingClientRect();
  moved = { x: e.clientX - x, y: e.clientY - y, min: x - b.left + 8, max: x + now.w - b.right - 8, up: y - b.top + 8, low: y + now.h - b.bottom - 8 };
  bar.setPointerCapture(e.pointerId); shutMenu();
});
bar.addEventListener("pointermove", (e) => { if (moved) bar.style.translate = `${clamp(e.clientX - moved.x, moved.min, moved.max)}px ${clamp(e.clientY - moved.y, moved.up, moved.low)}px`; });
for (const n of ["pointerup", "pointercancel"]) bar.addEventListener(n, () => { moved = null; });
const onBar = (e) => !!e.target.closest?.("#bar, #menu");
/** Keys while the bar is there. True when the key was for it. */
function barKey(e) {
  const inMenu = menu.contains(document.activeElement), list = [...(inMenu ? menu : bar).querySelectorAll("button:not(:disabled)")], at = list.indexOf(document.activeElement), button = at >= 0;
  const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  if (e.key === "Escape" && !menu.hidden) { shutMenu(true); return true; }
  // Options opened with the mouse has no focus yet: the first key goes into it, not to the bar behind it.
  if (!menu.hidden && !inMenu && step) { const all = menu.querySelectorAll("button"); all[step[0] + step[1] > 0 ? 0 : all.length - 1].focus(); return true; }
  if (!menu.hidden && !inMenu && ["Tab", "Enter", " "].includes(e.key)) { shutMenu(e.key !== "Tab"); if (e.key !== "Tab") return true; }
  if (e.key === "Tab") { if (inMenu) shutMenu(true); else list.at((at + (e.shiftKey ? -1 : 1) + (at < 0 && e.shiftKey ? 1 : 0)) % list.length).focus(); return true; }
  if ((e.key === "Enter" || e.key === " ") && button) { document.activeElement.click(); return true; }
  if (e.key === "Enter" || e.key === " ") { takeIt(); return true; }
  if (!step) return false;
  if (button) list.at((at + step[0] + step[1]) % list.length).focus();
  else if (way === "area") { const n = e.shiftKey ? 10 : 1; show({ ...chosen, x: chosen.x + step[0] * n, y: chosen.y + step[1] * n }); }
  return true;
}
keepDressing();                                      // the bar is light or dark as the rest of Mac_into_pc

// ---------- mouse and keys ----------
const ready = () => now && !stage.hidden;
stage.addEventListener("pointerdown", (e) => {
  if (!ready() || e.button !== 0 || onBar(e)) return;
  if (!menu.hidden) return shutMenu();
  document.activeElement?.blur?.();
  if (way && way !== "area") return takeIt();
  try { stage.setPointerCapture(e.pointerId); } catch { /* the pointer is gone already */ }
  if (way) { const at = pixel(e); held = { at, from: chosen, grip: grip(at) }; return; }
  start = pixel(e);
  draw(between(start, start));
});
stage.addEventListener("pointermove", (e) => {
  if (!ready()) return;
  if (held) return pullTo(pixel(e));
  if (way === "area") { stage.style.cursor = onBar(e) ? "" : cursorOf(grip(pixel(e))); return; }
  if (way === "window") return onBar(e) ? undefined : pick(e);
  if (way) return;
  if (start) draw(between(start, pixel(e))); else hair(pixel(e));
});
stage.addEventListener("pointerup", (e) => {
  if (held && e.button === 0) { held = null; if (chosen) store(); return; }
  if (!ready() || !start || e.button !== 0) return;
  const r = between(start, pixel(e));
  if (r.w > TINY && r.h > TINY) return finish(r);
  rest(); hair(pixel(e));
});
stage.addEventListener("pointercancel", () => { if (held) { held = null; return; } if (ready() && !way) rest(); });
// While the left button is down, the right one brings no pointer event of its own. When it goes up, not down: the rest of the
// click would reach the window below.
addEventListener("mouseup", (e) => { if (e.button === 2) stop(); });
addEventListener("contextmenu", (e) => e.preventDefault());
// The focus may only pass from the page to its window and back.
addEventListener("blur", () => { const was = now; setTimeout(() => { if (was && was === now && !document.hasFocus()) finish(null); }, 60); });
addEventListener("keydown", (e) => {
  e.preventDefault(); // Alt is often still down from the shortcut
  if (ready() && way && !(e.repeat && /Enter| /.test(e.key)) && barKey(e)) return;
  if (e.repeat) return;
  if (e.key === "Escape") stop();
  else if (e.code === "Space" && ready()) finish(all());
});
addEventListener("keyup", (e) => e.preventDefault());

on("shot-open", open);
Promise.resolve(call("shot_current")).then((o) => { if (o) open(o); }).catch((e) => console.warn("shot_current", e));

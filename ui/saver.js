// The screen with the big clock. As screen saver: a scene or the wallpaper, glass figures, and the first key or movement ends it.
// As lock screen it never ends by itself: saver/guard.js tells Rust what the user does, and only a new state takes it away.
import { call, on, live, keepDressing } from "./bridge.js";
import { say, told as guard } from "./saver/guard.js";
import { clock } from "./saver/clock.js";
import { shade } from "./saver/shade.js";
import { facts, align } from "./saver/extras.js";
import { face } from "./scenes/index.js";
import { open, swap } from "./scenes/layer.js";
if (!live) await import("./scenes/sample.js");

const $ = (id) => document.getElementById(id), root = document.documentElement, calm = matchMedia("(prefers-reduced-motion: reduce)");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
/** Nothing that is slow or never answers may hold up the screen. */
const within = (ms, p) => Promise.race([p, wait(ms).then(() => { throw new Error("too late"); })]);
let state = { on: false }, look = null, shown = null, opening = null, ground = null, desk = "", key = "", turn = 0, beat = 0, minute = 0, since = 0, from = null, leaving = false;

const lock = () => state.mode === "lock";
const night = () => { const t = look?.settings().theme ?? "dark"; return t === "auto" ? look.look().dark : t === "dark"; };
const now = () => { const m = /^(\d+):(\d+)$/.exec(state.now ?? ""), d = state.now && !m ? new Date(state.now) : new Date(); if (m) d.setHours(+m[1], +m[2]); return d; };   // `now`: only the sample data has it

const measure = (fresh) => { let p = null; try { p = shown ? shown.picture() ?? "?" : ground; } catch { p = "?"; } shade(p, fresh); };
/** At whole pixels of the screen, or pictures and icons get soft edges. */
const whole = (v) => Math.round(v * devicePixelRatio) / devicePixelRatio;
function time() {
  document.querySelector("header").style.top = `${whole(innerHeight * .0935)}px`; document.querySelector("footer").style.bottom = `${whole(innerHeight * .054)}px`;
  clock(now(), look?.settings().clock24 ?? true, state.locale); align();
}
function tick() {
  clearTimeout(beat);
  if (!state.on || document.hidden) return;
  minute = Math.floor(Date.now() / 60000); watch(true);
}
/** On the minute, and every 5 s in case the clock was set or the computer slept. With each new minute the figures go a few pixels
 *  to another place against burn-in. The picture is measured each time: the lights of a scene move behind the figures. */
function watch(fresh) {
  const m = Math.floor(Date.now() / 60000);
  if (m !== minute) {
    minute = m;
    root.style.setProperty("--dx", `${whole(Math.random() * 16 - 8)}px`); root.style.setProperty("--dy", `${whole(Math.random() * 12 - 6)}px`);
  }
  time(); measure(fresh === true);   // it measures behind the words, so they must stand
  beat = setTimeout(watch, Math.min(5000, 60000 - Date.now() % 60000 + 30));
}

// ---------- coming and going
/** Shows what must be seen now. While that is still being built a further call waits for it and does not begin anew. */
async function picture() {
  let what = state.scene || "wallpaper", v = state.v, w = {};
  try { w = await within(what === "wallpaper" ? 1500 : 600, call("wallpaper_state")); } catch (e) { console.warn("wallpaper", e); }
  if (!state.on) return;
  desk = w.what || "";
  if (what === "wallpaper") { what = w.what || "windows"; v = w.what ? w.v : v; }
  const dark = night(), next = `${what} ${v} ${what.startsWith("scene:") ? dark : ""}`;
  if (next === key && (shown || opening)) return opening;
  key = next;
  const p = opening = build(++turn, what, v, dark).finally(() => { if (opening === p) opening = null; });
  return p;
}
async function build(mine, what, v, dark) {
  const scene = what.startsWith("scene:"), o = { v, dark };
  if (!live) Object.assign(o, { at: state.at, hour: state.hour });
  // Only the first picture begins where the desktop was, and only when it is the one of the desktop. Later that moment is long gone.
  else if (!shown) { if (what === desk) Object.assign(o, { at: state.at, shows: state.hour }); }
  else if (shown.what === what && shown.v === v) o.at = moment(shown)?.[0];
  // The colours of the scene stand there until it is drawn.
  if (lock() && scene && !shown) face(what.slice(6), dark).then((f) => { if (mine === turn && !shown) { $("ground").style.background = f.css; ground = f.picture; tick(); } }).catch((e) => console.warn("ground", e));
  let l = null;
  for (const w of [what, "windows", "scene:dunes"]) {
    const p = open($("stage"), w, w === what ? o : { v, dark });
    try { l = await within(6000, p); Object.assign(l, { what: w, v }); break; } catch (e) { console.warn("saver", w, e); p.then((late) => { late.stop(); late.el.remove(); }, () => {}); }
    if (mine !== turn) return;
  }
  if (!l || mine !== turn || !state.on) { l?.stop(); l?.el.remove(); return; }
  swap(shown, l); shown = l;
  if (calm.matches) l.pause();
}
const moment = (l) => { try { return l?.moment() ?? null; } catch { return null; } };
async function begin() {
  leaving = false; from = null; since = performance.now(); root.classList.remove("off", "covered");
  const letters = Promise.all([document.fonts.load("400 100px Inter"), document.fonts.load("600 23px Inter"), document.fonts.load("16px Symbols")]).catch(() => {}), it = picture().catch((e) => console.warn("picture", e));
  if (lock()) {
    await Promise.race([letters, wait(250)]);
    if (!state.on) return;
    tick(); root.offsetWidth; root.classList.add("on");   // the clock at once, the picture when it stands
    letters.then(() => { if (state.on) time(); });
  }
  await Promise.all([it, letters]);
  if (!state.on || leaving) return;
  tick(); requestAnimationFrame(() => { if (state.on) root.classList.add("on"); });
}
function end(was) {
  clearTimeout(beat); turn++; key = ""; opening = null;
  const l = shown, lift = was === "lock"; shown = ground = null;
  if (lift) {
    // The desktop goes on where this picture is, and both slow down together. Another picture than its own has nothing to tell it.
    const m = l?.what === desk ? moment(l) : null;
    say("scene", { at: m?.[0] ?? null, hour: m?.[1] ?? null });
    root.classList.toggle("covered", !!l);
    if (l && look?.settings().wallpaper_rest) l.pause(2.8);
    const i = l?.el.querySelector(":scope > img");
    if (i) { i.style.transform = getComputedStyle(i).transform; i.style.animation = "none"; i.offsetWidth; }
    root.classList.replace("on", "off") || root.classList.add("off");
    if (i) i.style.transform = "none";
  } else { root.classList.remove("on"); root.classList.add("off"); }
  if (l) setTimeout(() => { l.stop(); l.el.remove(); }, lift ? 1100 : 260);
}
async function leave() {
  if (leaving || !state.on || lock()) return;
  leaving = true;
  // With a lock nothing of the desktop may show on the way out.
  if (!state.locks) { root.classList.remove("on"); root.classList.add("off"); await wait(250); }
  if (lock()) { leaving = false; return; }   // it became the lock screen meanwhile
  try { await call("saver_end"); } catch (e) { console.warn("saver_end", e); leaving = false; }
}

function told(v) {
  const was = state; state = v;
  guard(v);
  try { facts(v, look?.settings().bar_percent); } catch (e) { console.warn("facts", e); }
  if (v.on && !was.on) begin(); else if (!v.on && was.on) end(was.mode);
  else if (v.on) {
    if (v.mode !== was.mode) {
      since = performance.now();
      if (lock()) { leaving = false; time(); root.classList.remove("off", "covered"); root.classList.add("on"); }   // also when it was on its way out
    }
    picture().then(tick, tick);
  }
}

// The screen saver. As lock screen guard.js has taken the keys before they come here.
addEventListener("keydown", (e) => { e.preventDefault(); leave(); });
addEventListener("pointerdown", leave);
addEventListener("wheel", leave, { passive: true });
addEventListener("pointermove", (e) => {
  if (performance.now() - since < 800) return;   // the hand is still on the mouse
  from ??= [e.screenX, e.screenY];
  if (Math.hypot(e.screenX - from[0], e.screenY - from[1]) > 6) leave();
});
addEventListener("contextmenu", (e) => e.preventDefault());
addEventListener("resize", () => { if (state.on) tick(); });
document.addEventListener("visibilitychange", tick); addEventListener("focus", tick);
calm.addEventListener("change", () => { if (shown) calm.matches ? shown.pause() : shown.resume(); });

let heard = false;
const again = () => { facts(state, look?.settings().bar_percent); if (state.on) picture().then(tick, tick); };
const listening = Promise.all([on("saver-changed", (v) => { heard = true; told(v); }), on("settings-changed", () => { if (state.on) again(); }), on("look-changed", () => { if (state.on) again(); })]);
const dressed = keepDressing().then((l) => { look = l; });
await Promise.race([Promise.all([listening, dressed]), wait(500)]);   // theme and clock are good to know first, but nothing waits for them
dressed.then(() => { if (state.on) again(); });
for (let s = 1; !heard; s = Math.min(30, s * 2)) {
  try { const v = await call("saver_state"); if (!heard) told(v); break; } catch (e) { console.warn("saver", e); await wait(s * 1000); }
}

// The moving wallpaper: shows what wallpaper_state says and fades from one to the next.
import { call, on, live, keepDressing } from "./bridge.js";
import { open, swap } from "./scenes/layer.js";
if (!live) await import("./scenes/sample.js");

const stage = document.getElementById("stage"), calm = matchMedia("(prefers-reduced-motion: reduce)");
const AGAIN = 20 * 60e3;   // a new still that often while a scene moves: the light goes with the hour, and the accent with the still
const REST = 3000;       // so long it runs on after the lock screen before it stands still
let state = null, look = null, shown = null, key = "", turn = 0, sent = 0, later = 0, flow = null, owed = 0, until = 0, begin = null;
// Where the clock screen begins: it shows the same.
window.moment = () => shown?.moment() ?? null;

const night = () => { if (!look) return undefined; const t = look.settings().theme; return t === "auto" ? look.look().dark : t === "dark"; };
// While the lock screen goes away over it, it runs already.
const lifts = () => performance.now() < until;
const moves = () => !!state && (state.moving || (lifts() && state.why === "saver")) && !calm.matches;
function move() {
  clearTimeout(later);
  if (!shown) return;
  if (owed) {   // the lock screen went: a few seconds of movement from its moment on, as soon as somebody can see it
    const old = performance.now() - owed > 10e3, free = state.moving || state.why === "saver";
    if (old || free) owed = 0;
    if (free && !old && !calm.matches) {
      until = performance.now() + REST; shown.resume(true);
      if (state.rest) shown.pause(REST / 1000 - .2);
    }
  }
  if (lifts()) later = setTimeout(rested, until - performance.now() + 20);
  if (state.rest) { if (!lifts() || !moves()) { until = 0; clearTimeout(later); shown.pause(); } return; }
  moves() ? shown.resume() : shown.pause();
  if (lifts()) return;
  // After a rest the light first walks to the new hour, so never at once.
  if (moves() && shown.scene && !shown.flat && !document.hidden) later = setTimeout(() => { still(shown); move(); }, Math.max(30e3, AGAIN - (performance.now() - sent)));
}

/** Three seconds later. With `rest` it stands now, and no clock runs any more. */
function rested() {
  until = 0;
  if (state.rest && shown?.scene && !shown.flat && performance.now() - sent > AGAIN) still(shown);
  move();
}

/** A still for everybody who needs the wallpaper as a picture: the glass, Windows itself. */
async function still(l) {
  const c = l.picture();
  if (!c) return;
  sent = performance.now();
  const s = document.createElement("canvas"); s.width = 960; s.height = Math.round(960 * c.height / c.width);
  const x = s.getContext("2d"); x.imageSmoothingQuality = "high"; x.drawImage(c, 0, 0, s.width, s.height);
  try { await call("wallpaper_still", { png: s.toDataURL("image/jpeg", .92).split(",")[1], v: l.v ??= state.v }); } catch (e) { console.warn("still", e); }
}

const wanted = () => { const w = state.what || ""; return w && `${w} ${state.v} ${w.startsWith("scene:") ? night() : ""}`; };
async function update() {
  if (!state) return;
  const what = state.what || "", scene = what.startsWith("scene:"), next = wanted();
  if (next === key) return move();
  key = next;
  let said = false; // both players of a film may fail, and it counts once
  const mine = ++turn, v = state.v, tell = (why) => { if (mine === turn && !said) { said = true; call("wallpaper_failed", { why, v }).catch((e) => console.warn("failed", e)); } };
  if (!what) { swap(shown, null); shown = begin = null; return move(); }
  const bad = what === "film" ? "This film cannot be played here." : "This picture cannot be shown.";
  // From the moment of the lock screen, or in another light from the second that is seen now. `begin` counts once: soon it is long gone.
  const same = shown && shown.what === what && shown.of === v ? shown.moment() : null, from = !live ? { at: state.at, hour: state.hour } : begin ? { at: begin[0], shows: begin[1] } : { at: same?.[0] };
  begin = null;
  let l;
  try { l = await open(stage, what, { v, dark: night(), ...from, failed: () => tell(bad), fresh: () => { if (l && l === shown) still(l); } }); }
  catch (e) { console.warn("wallpaper", e); if (mine === turn) begin = null; return tell(bad); }
  if (mine !== turn) { l.stop(); l.el.remove(); return; }
  Object.assign(l, { scene, what, of: v, key: next });
  if (begin) { l.seek(...begin); begin = null; }   // the lock screen went meanwhile
  if (scene) still(l);
  swap(shown, l); shown = l; move();
}

const told = (v) => {
  const fresh = flow !== null && v.flow != null && v.flow !== flow;
  state = v; flow = v.flow ?? 0;
  if (fresh) {
    owed = performance.now(); begin = v.at != null ? [v.at, v.hour] : null;
    if (begin && shown && shown.key === wanted()) { shown.seek(...begin); begin = null; }
  }
  update();
};
await Promise.all([on("wallpaper-changed", told), on("settings-changed", update), on("look-changed", update)]);
calm.addEventListener("change", move); document.addEventListener("visibilitychange", move);
look = await keepDressing();
for (let s = 1; !state; s = Math.min(30, s * 2)) {
  try { const v = await call("wallpaper_state"); if (!state) told(v); } catch (e) { console.warn("wallpaper", e); await new Promise((r) => setTimeout(r, s * 1000)); }
}
update();

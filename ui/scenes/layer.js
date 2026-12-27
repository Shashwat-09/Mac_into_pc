// One full-size sheet of a moving wallpaper: a scene, a film or a picture. The wallpaper page and the clock screen share it.
import { filmUrl, wallUrl } from "../bridge.js";
import { start } from "./index.js";

const FADE = 800;
const until = (el, good) => new Promise((ok, no) => { el.addEventListener(good, ok, { once: true }); el.addEventListener("error", () => no(new Error("load")), { once: true }); });
const layer = (stage, ...inside) => { const d = document.createElement("div"); d.className = "layer"; d.append(...inside); stage.append(d); return d; };

async function scene(stage, id, o) {
  const c = document.createElement("canvas"), el = layer(stage, c), s = await start(c, id, o);
  return { el, stop: s.stop, pause: s.pause, resume: s.resume, seek: s.seek ?? (() => {}), moment: () => s.flat ? null : [s.time, s.hour], picture: () => s.frame(), flat: s.flat };
}

async function picture(stage, url) {
  let i;
  // With crossOrigin its light can be measured. A picture that comes without leave for that is still shown.
  for (const cors of [true, false]) {
    i = new Image(); i.alt = ""; if (cors) i.crossOrigin = "anonymous"; i.src = url;
    try { await i.decode(); break; } catch (e) { if (!cors) throw e; }
  }
  return { el: layer(stage, i), stop() {}, pause() { i.classList.add("rests"); }, resume() { i.classList.remove("rests"); }, seek() {}, moment: () => null, picture: () => i };
}

/** Two players take turns: the next one already stands on its first picture when the other ends, so there is no gap. */
async function film(stage, url, failed, at) {
  const make = () => { const v = document.createElement("video"); v.muted = true; v.playsInline = true; v.disablePictureInPicture = true; v.preload = "auto"; v.crossOrigin = "anonymous"; v.src = url; return v; };
  let a = make(), b = null, moving = true, dead = false, turning = 0, slows = 0;
  const el = layer(stage, a);
  try { await until(a, "loadeddata"); } catch (e) { el.remove(); throw e; }
  const play = (v) => v.play().catch((e) => { if (!dead && moving && e.name !== "AbortError") failed(); });
  const soft = a.duration > 6 && a.duration < 1e6;   // long enough to hide the seam in a fade
  const next = () => {
    if (turning || dead || !b) return;
    const from = a, to = b; [a, b] = [b, a]; el.append(to); to.style.transition = "none"; to.style.opacity = soft ? 0 : 1;
    play(to);
    to.offsetWidth; to.style.transition = ""; to.style.opacity = 1;
    turning = setTimeout(() => { turning = 0; from.pause(); from.currentTime = 0; el.prepend(from); }, soft ? FADE + 100 : 120);
  };
  b = make(); el.prepend(b);
  for (const v of [a, b]) {
    v.addEventListener("error", () => { if (!dead) failed(); });
    v.addEventListener("timeupdate", () => { if (soft && v === a && v.duration - v.currentTime < FADE / 1000 + .15) next(); });
    v.addEventListener("ended", () => { if (v === a) next(); });
  }
  const seek = (t) => { if (Number.isFinite(t) && t >= 0) a.currentTime = Number.isFinite(a.duration) ? Math.min(t, Math.max(0, a.duration - .2)) : t; };
  const speed = (r) => { clearInterval(slows); slows = 0; a.playbackRate = b.playbackRate = r; };
  const halt = () => { speed(1); a.pause(); if (turning) b.pause(); };
  if (at) { seek(at); await Promise.race([new Promise((r) => a.addEventListener("seeked", r, { once: true })), new Promise((r) => setTimeout(r, 500))]); }
  play(a);
  return {
    el, picture: () => a, seek, moment: () => [a.currentTime, 0],
    stop() { dead = true; clearInterval(slows); clearTimeout(turning); for (const v of [a, b]) { v.pause(); v.removeAttribute("src"); v.load(); } },
    /** seconds: slows down for so long. */
    pause(seconds) {
      moving = false;
      if (!seconds || a.paused) return halt();
      const from = performance.now(); clearInterval(slows);
      slows = setInterval(() => { const x = 1 - (performance.now() - from) / 1000 / seconds; if (x <= .1) halt(); else a.playbackRate = b.playbackRate = Math.max(.07, x * x * (3 - 2 * x)); }, 100);
    },
    resume() { moving = true; speed(1); play(a); },
  };
}

/** what: "scene:<name>" | "film" | "picture" | "windows" (the wallpaper of Windows). The sheet is there when this resolves, still unseen.
 *  moment() -> [second, hour], or null when it has none; seek(second, hour) goes there. */
export function open(stage, what, { v = 0, failed = () => {}, ...o } = {}) {
  if (what.startsWith("scene:")) return scene(stage, what.slice(6), o);
  if (what === "film") return film(stage, filmUrl(v), failed, o.at);
  return picture(stage, what === "picture" ? filmUrl(v) : wallUrl(v));
}

/** Fades `next` in over `old` and then lets the old one go. Either may be null. */
export function swap(old, next) {
  if (next) { next.el.offsetWidth; next.el.classList.add("on"); } else old?.el.classList.remove("on");
  if (old) setTimeout(() => { old.stop(); old.el.remove(); }, FADE + 60);
}

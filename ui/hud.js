// The sheet for volume and brightness. The app decides when it comes and goes (app/src/hud.rs): it hears the keys and knows
// where the pointer is. This page draws, and moves the level when the slider is pulled. It has no clock of its own.
import { call, keepDressing, live, on, relight } from "./bridge.js";
import { glass } from "./glass.js";
import { glyph } from "./icons.js";
import { setText, slider } from "./panel/parts.js";

if (!live) await import("./hud-sample.js");
const $ = (id) => document.getElementById(id);
const sheet = $("sheet"), sign = $("sign"), sun = $("sun"), level = $("level"), said = $("said");
const pane = glass(sheet, { toned: relight, radius: 32 });

let now = null, last = 0, look = null, under, ready = null, named = "";
const dressed = keepDressing().then((d) => { look = d; });
const asked = (q) => matchMedia(q).matches;
const options = () => {
  const s = look?.settings(), calm = asked("(prefers-reduced-transparency: reduce)") || asked("(prefers-contrast: more)") || asked("(forced-colors: active)");
  return { want: s?.theme ?? "auto", skin: calm ? "solid" : s?.skin ?? "glass", dark: look?.look()?.dark ?? true };
};
for (const e of ["settings-changed", "look-changed"]) on(e, () => { if (now) pane.restyle(options()); });

const bar = slider({ label: "Volume", thin: true, change: pull });
level.append(bar.node);
/** Whole pixels of the screen, or some slits would be wider than others. */
function cut() {
  const d = devicePixelRatio, px = (v) => `${Math.max(1, Math.round(v * d)) / d}px`;
  bar.node.style.setProperty("--piece", px(12.67)); bar.node.style.setProperty("--slit", px(1.1));
}
cut();
addEventListener("resize", cut);

const signOf = (h) => h.kind === "brightness" ? (h.level < 50 ? "sunlow" : "sun")
  : h.muted || !h.device ? "mute" : h.level === 0 ? "volume0" : h.level < 34 ? "volume1" : h.level < 67 ? "volume2" : "volume";
function fill(h) {
  if (bar.dragging) h = { ...h, level: bar.value }; // the hand knows better than the app
  now = h;
  const light = h.kind === "brightness", silent = !light && !h.device, what = light ? "Brightness" : "Volume";
  sheet.classList.toggle("silent", silent);
  sign.dataset.on = signOf(h);
  if (light) setText(sun, glyph(signOf(h)));
  // The name of the device is not shown, as on the Mac, but said: at the opening, and when it is another one.
  const device = silent ? "" : h.device || "Display", news = device !== named ? `, ${device}` : "";
  named = device;
  bar.node.setAttribute("aria-label", `${what}, ${device}`);
  bar.node.classList.toggle("off", h.muted);
  bar.set(h.level);
  bar.node.setAttribute("aria-valuetext", h.muted ? `Muted, ${h.level}%` : `${h.level}%`);
  setText(said, silent ? "No sound output" : (h.muted ? "Muted" : `${what} ${h.level}%`) + news);
}

async function show(h) {
  if (!h) { now = null; named = ""; sheet.classList.add("away"); return; }
  if (h.v <= last) return; // the event and the first question may both bring it
  last = h.v;
  fill(h);
  // One picture for as long as the sheet is there: a new one means that it opens anew.
  const g = h.glass, key = g ? g.url ?? g.v : null;
  if (!ready || key !== under) {
    under = key;
    ready = (async () => {
      // The light and the tone need the settings; a sheet without them is better than none.
      await Promise.race([dressed, new Promise((r) => setTimeout(r, 500))]);
      await pane.show(g ? g.url ?? `http://vt.localhost/backdrop?v=${g.v}` : null, g && { x: g.x - sheet.offsetLeft, y: g.y - sheet.offsetTop, w: g.w, h: g.h }, options());
    })();
  }
  await ready;
  if (now) sheet.classList.remove("away");
}

async function pull(v, dragging) {
  if (!now) return;
  const { kind } = now;
  fill({ ...now, level: v });
  try { await call("set_control", { name: kind, value: v }); } catch (e) {
    if (dragging || !now) return; // the end of the pull tries once more and decides
    if (kind === "volume" && String(e).startsWith("No sound output")) return fill({ ...now, device: "" });
    try { // back to what it really is
      const s = await call("status");
      if (now?.kind !== kind) return;
      fill(kind === "volume" ? { ...now, level: s.volume?.level ?? 0, muted: !!s.volume?.muted, device: s.volume?.device ?? "" } : { ...now, level: s.brightness ?? now.level });
    } catch (e2) { console.warn("status", e2); }
  }
}
addEventListener("contextmenu", (e) => e.preventDefault());

// Listen first: what comes in between would be lost.
on("hud-changed", show).then(() => call("hud_state")).then((h) => { if (h) show(h); }).catch((e) => console.warn("hud_state", e));

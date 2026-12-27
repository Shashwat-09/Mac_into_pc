// The frame of our own windows: which one is in front, square corners when a window fills the screen, and the bit of wallpaper
// that shines through its side. See window.css.
import { call, live, on, wallpaperUrl } from "./bridge.js";

const root = document.documentElement, set = (k, v) => root.style.setProperty(k, v);
root.classList.add("win");
const away = !live && new URLSearchParams(location.search).has("away"); // sample browser: how it looks behind others
const front = () => root.classList.toggle("away-win", live ? !document.hasFocus() : away);
const full = () => root.toggleAttribute("data-full", live && innerWidth >= screen.availWidth - 1 && innerHeight >= screen.availHeight - 60);
for (const e of ["focus", "blur"]) addEventListener(e, front);
addEventListener("resize", full);
front(); full();

/** Where the window stands on its screen, in css px; the app tells it while the window moves ("window-place"). */
const place = (x = screenX, y = screenY) => { set("--wx", -x + "px"); set("--wy", -y + "px"); };
const paper = () => {
  if (!live) return small("/__wall.jpg");
  set("--wall", `url("${wallpaperUrl()}&t=${Date.now()}")`);
};
/** Sample browser: the wallpaper made tiny is a blurred one. */
function small(src) {
  const img = new Image(), c = document.createElement("canvas");
  c.width = 32; c.height = 20;
  img.onload = () => { c.getContext("2d").drawImage(img, 0, 0, 32, 20); set("--wall", `url("${c.toDataURL()}")`); };
  img.src = src;
}
const measure = () => { const [w, h] = live ? [screen.width, screen.height] : [1600, 1000]; set("--ww", w + "px"); set("--wh", h + "px"); place(); };
measure(); paper();
addEventListener("focus", () => place());
on("window-place", (p) => place(p?.x, p?.y));
let paperNow = null;
on("look-changed", (l) => { measure(); if (l?.wallpaper !== paperNow) { paperNow = l?.wallpaper; paper(); } });

// A pointer that rests on the green button asks for the panel with the sizes (app/src/tile.rs), as on the windows of other
// programs (vt_win::lights, the same 450 ms). Only the Finder and the settings have it: in a small window green means something else.
const green = document.querySelector(".lights #zoom");
if (green) {
  let timer = 0;
  const tile = (button) => Promise.resolve(call("tile_at", { button })).catch(() => { /* no panel then, the button works */ });
  const gone = () => { clearTimeout(timer); timer = 0; tile(null); };
  green.removeAttribute("title");   // the yellow words of Windows would lie over the panel; it still has its name for screen readers
  green.addEventListener("pointerenter", (e) => {
    if (e.buttons || e.pointerType === "touch") return;
    clearTimeout(timer);
    timer = setTimeout(() => { timer = 0; const { x, y, width, height } = green.getBoundingClientRect(); if (width) tile([x, y, width, height]); }, 450);
  });
  for (const e of ["pointerleave", "pointerdown"]) green.addEventListener(e, gone);
  addEventListener("pagehide", gone);
  document.addEventListener("visibilitychange", () => { if (document.hidden) gone(); });
}

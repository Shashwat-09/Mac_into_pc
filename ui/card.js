// The last screenshot, for a few seconds. The app decides when it goes (app/src/shots.rs): it knows where the mouse is even
// when this page does not hear of it.
import { call, keepDressing, live, on, relight, shotUrl } from "./bridge.js";
import { glass } from "./glass.js";
import { paint } from "./icons.js";
import { mockGlass } from "./popup.js";

const $ = (id) => document.getElementById(id);
const sheet = $("sheet"), frame = $("frame"), open = $("open"), picture = $("picture"), words = $("words"), oops = $("oops"), copy = $("copy"), reveal = $("reveal");
paint();
const pane = glass(sheet, { toned: relight });

let now = null, look = null;
const dressed = keepDressing().then((d) => { look = d; });
const asked = (q) => matchMedia(q).matches;
const options = () => {
  const s = look?.settings(), calm = asked("(prefers-reduced-transparency: reduce)") || asked("(prefers-contrast: more)") || asked("(forced-colors: active)");
  return { want: s?.theme ?? "auto", skin: calm ? "solid" : s?.skin ?? "glass", dark: look?.look()?.dark ?? true };
};
for (const e of ["settings-changed", "look-changed"]) on(e, () => { if (now) pane.restyle(options()); });

async function show(c) {
  if (!c) { now = null; sheet.classList.add("away"); return; }
  if (now?.v === c.v) return; // the event and the first question may both bring it
  now = c;
  const file = c.path?.split("\\").pop();
  words.textContent = c.problem ?? (file ? "Screenshot saved" : "Copied");
  words.classList.toggle("quiet", !!file && !c.problem); // for the screen reader only: the picture shows it
  sheet.classList.toggle("words", !!c.problem);
  copy.hidden = reveal.hidden = !file;
  open.disabled = !file;
  open.title = file ?? "";
  oops.hidden = true;
  frame.style.setProperty("--w", c.w || 16); frame.style.setProperty("--h", c.h || 9);
  if (c.problem) picture.removeAttribute("src"); else picture.src = shotUrl("card", c.v);
  // The light and the tone need the settings; a sheet without them is better than none.
  await Promise.race([dressed, new Promise((r) => setTimeout(r, 500))]);
  const g = live ? c.glass : await mockGlass(sheet);
  const map = g && { x: g.x - sheet.offsetLeft, y: g.y - sheet.offsetTop, w: g.w, h: g.h };
  await Promise.all([pane.show(g ? g.url ?? `http://vt.localhost/backdrop?v=${g.v}` : null, map, options()), c.problem ? null : picture.decode().catch(() => {})]);
  if (now === c) sheet.classList.remove("away");
}

const FAILED = { open: "The picture did not open.", reveal: "The folder did not open.", copy: "The picture was not copied.", close: "" };
async function act(what) {
  const c = now;
  oops.hidden = true;
  try {
    await call("shot_action", { what });
    if (what === "copy" && now === c) { words.textContent = "Copied"; words.classList.remove("quiet"); }
  } catch (e) {
    if (now !== c || !FAILED[what] || e === "Closed.") return;   // quick look went on to a newer file
    oops.textContent = typeof e === "string" && e.trim() && e.length <= 90 ? e : FAILED[what];
    oops.hidden = false;
  }
}
for (const what of Object.keys(FAILED)) $(what).addEventListener("click", () => act(what));
addEventListener("contextmenu", (e) => e.preventDefault());

on("shot-card", show);
Promise.resolve(call("shot_card")).then((c) => { if (c) show(c); }).catch((e) => console.warn("shot_card", e));

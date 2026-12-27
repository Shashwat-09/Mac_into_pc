// One small window: which kind it is and what it shows comes from the app (small_start), the page itself from small/<kind>.js.
// A kind exports: title, width (css px), css (true: small/<kind>.css) and show(page, arg, { close, fit, setTitle, call, on }).
import { call, drawn, keepDressing, live, samples } from "./bridge.js";
import { paint } from "./icons.js";
import "./window.js";

const KINDS = ["info", "copy", "replace", "force", "about"];
if (!live) samples.small_start ??= () => ({ what: new URLSearchParams(location.search).get("what") ?? "about", arg: null });
const page = document.getElementById("page"), frame = document.getElementById("frame"), title = document.getElementById("title");
const close = () => Promise.resolve(call("small_close")).catch(() => {});
document.getElementById("close").addEventListener("click", close);
addEventListener("keydown", (e) => { if (!e.defaultPrevented && (e.key === "Escape" || (e.ctrlKey && e.key.toLowerCase() === "w"))) { e.preventDefault(); close(); } });
paint();
keepDressing();
let width = 300;
/** The window becomes as high as its page. */
const fit = () => Promise.resolve(call("small_size", { w: width, h: Math.ceil(frame.scrollHeight) })).catch(() => {});
try {
  const { what, arg } = await call("small_start");
  if (!KINDS.includes(what)) throw "This window is not known.";
  const kind = await import(`./small/${what}.js`);
  width = kind.width ?? width;
  if (kind.css) await new Promise((done) => { const l = document.createElement("link"); l.rel = "stylesheet"; l.href = `small/${what}.css`; l.onload = l.onerror = done; document.head.append(l); });
  title.textContent = document.title = kind.title ?? "";
  frame.style.width = live ? "" : width + "px";
  await kind.show(page, arg, { close, fit, setTitle: (t) => { title.textContent = document.title = t; }, call });
} catch (e) {
  const p = document.createElement("p"); p.setAttribute("role", "alert"); p.textContent = typeof e === "string" ? e : "This window could not be filled. Close it and try again."; page.append(p);
}
await fit(); new ResizeObserver(fit).observe(frame);
drawn();

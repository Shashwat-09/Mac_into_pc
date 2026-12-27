// Copying and moving: what, how far, how long still. The work goes on when this window is hidden, and the dock has it in the list of the Finder;
// × stops it after the file under way.
// arg: { work, run } of app/src/finder.rs, which sends `copy-at` five times a second. The other two windows of the Finder take their small helpers from here.
import { call, iconUrl, live, on, sharp } from "../bridge.js";
import { paint } from "../icons.js";

export const title = "", width = 404, css = true;
export const el = (tag, cls = "", text = "") => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
/** Sizes as the Mac counts them: 1 KB is 1,000 bytes; megabytes with one digit behind the point, gigabytes with two. */
export function bytes(n) {
  if (n == null) return "--";
  if (n < 1000) return n === 1 ? "1 byte" : n ? `${n} bytes` : "Zero bytes";
  let i = 0; n /= 1000; while (n >= 999.5 && i < 4) { n /= 1000; i++; }
  return `${+n.toFixed(Math.min(i, 2))} ${["KB", "MB", "GB", "TB", "PB"][i]}`;
}
if (live) import("../finder/folders.js").catch(() => {});   // it follows icons that Windows is slow with
const samples = live ? null : await import("./sample.js");
/** The picture of a file or folder. */
export function icon(path, size, isDir) {
  const img = el("img"), px = sharp(size);
  img.alt = ""; img.width = img.height = size; img.draggable = false;
  img.src = samples ? samples.picture(path, isDir) : iconUrl(path, px) + (isDir ? "&dir=1" : "");
  return img;
}
/** The three drops of the window: null for a grey one, { label, sign, run } for one that does something, "lit" for one that is only coloured. */
export function lights(red, yellow, green) {
  const row = document.querySelector(".shead .lights"), close = row.querySelector("#close");
  if (red === null) close.disabled = true; else if (red) close.title = close.ariaLabel = red;
  const kinds = [["yel", yellow], ["gre", green]].map(([cls, l]) => {
    const e = el(l?.run ? "button" : "span", l ? cls : "");
    if (l?.run) { e.type = "button"; e.title = e.ariaLabel = l.label; const s = el("i", "ic"); s.dataset.ic = l.sign; e.append(s); e.addEventListener("click", l.run); }
    return e;
  });
  row.replaceChildren(close, ...kinds); paint(row);
}

const about = (n, one, many = `${n} ${one}s`) => n === 1 ? `About ${/^[aeiou]|^hour/.test(one) ? "an" : "a"} ${one}` : `About ${many}`;
/** "About 10 seconds", "About a minute", "About 2 hours" */
export function timeLeft(s) {
  if (s == null) return "Estimating time\u2026";
  if (s < 5) return "A few seconds";
  if (s < 55) { const n = Math.max(5, Math.round(s / 5) * 5); return about(n, "second"); }
  if (s < 3300) return about(Math.max(1, Math.round(s / 60)), "minute");
  return s < 82800 ? about(Math.round(s / 3600), "hour") : about(Math.round(s / 86400), "day");
}
const VERBS = { copied: "Copying", moved: "Moving", "copied or moved": "Copying", "put back": "Putting back" };
/** A long name loses its middle: its beginning and its ending say more. */
export const middle = (name, most) => { const all = [...name]; return all.length <= most ? name : `${all.slice(0, Math.ceil(most * .6)).join("").trimEnd()}\u2026${all.slice(-Math.floor(most * .4)).join("").trimStart()}`; };
/** The two lines for a state of the work. `most`: letters that have room in the first. */
export function words(s, most = Infinity) {
  const verb = VERBS[s.verb] ?? "Copying", to = s.to ? ` to \u201c${middle(s.to, most / 3)}\u201d` : "";
  const what = s.count === 1 ? `\u201c${middle(s.name, Math.max(16, most - verb.length - to.length - 3))}\u201d` : `${s.count.toLocaleString("en")} items`;
  const first = `${verb} ${what}${to}`;
  if (s.stops) return [first, "Stopping after this file\u2026"];
  if (s.part == null) return [first, "Preparing\u2026"];
  const size = s.bytes ? `${bytes(s.bytes * s.part)} of ${bytes(s.bytes)} \u2013 ` : "";
  return [first, size + timeLeft(s.left)];
}

export async function show(page, arg, { close, setTitle }) {
  const s = await call("copy_state", arg);
  if (!s) return close();   // it was quicker than this window
  document.body.classList.add("copying");
  // Closed it could not come back while the work goes on, so whatever closes a window hides this one.
  const hide = () => call("copy_hide", { title: words(last)[0] }).catch(() => say("This window cannot be hidden."));
  lights("Hide: the work goes on", { label: "Hide: the work goes on", sign: "minus", run: hide });
  document.getElementById("close").addEventListener("click", (e) => { e.stopImmediatePropagation(); hide(); }, true);
  on("copy-close", hide);   // Alt+F4
  addEventListener("keydown", (e) => { if (e.key === "Escape" || (e.ctrlKey && e.key.toLowerCase() === "w")) { e.preventDefault(); hide(); } }, true);
  const row = el("div", "job"), line = el("p", "cut what"), bar = el("div", "far"), fill = el("i"), more = el("p", "cut num more"), stop = el("button", "stop");
  bar.setAttribute("role", "progressbar"); bar.setAttribute("aria-labelledby", line.id = "what"); bar.append(fill);
  stop.type = "button"; stop.title = stop.ariaLabel = "Stop"; stop.append(el("i"));
  stop.addEventListener("click", async () => {
    stop.disabled = true;
    try { await call("copy_stop", { work: arg?.work }); draw({ ...last, stops: true }); }
    catch { say("It could not be stopped. Try again."); }
  });
  row.append(icon(s.path, 32, s.count === 1 && s.is_dir), line, bar, stop, more); page.replaceChildren(row);
  let last = s, oops = "", over;
  function say(text) { oops = text; draw(last); clearTimeout(over); over = setTimeout(() => { oops = ""; draw(last); }, 4000); }
  function draw(now) {
    if (now.run !== last.run) return;
    last = now;
    const [first, second] = words(now, 49), part = now.part ?? 0;
    if (line.textContent !== first) { line.textContent = first; setTitle(""); document.title = line.title = words(now)[0]; }
    more.textContent = oops || second; fill.style.width = `${part * 100}%`;
    bar.classList.toggle("wait", now.part == null); stop.disabled = now.stops;
    if (now.part == null) bar.removeAttribute("aria-valuenow"); else bar.setAttribute("aria-valuenow", Math.round(part * 100));
  }
  on("copy-at", draw);
  draw(s);
}

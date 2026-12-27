// Sample windows for the browser: plain sheets stand in for the live pictures, and travel as the real ones do.
// ?n=5 how many, ?min=2 minimized ones among them, ?max the first one is maximized, ?mac the two of a real Mac, ?desks=3,
// ?dock our dock over it, as in the app, ?wall=<colour> a plain wallpaper.
import { samples, emitMock } from "../bridge.js";

const P = new URLSearchParams(location.search), mac = P.has("mac"), n = mac ? 2 : +(P.get("n") ?? 5), min = +(P.get("min") ?? 0);
const names = [["Site plan, revision C", "Revit"], ["Quarterly notes", "Word"], ["Inbox", "Chrome"], ["Terminal", "Terminal"], ["Downloads", "Finder"], ["Holiday pictures", "Photos"], ["Budget 2027", "Excel"], ["Weather for Saturday", "Edge"], ["Morning playlist", "Spotify"], ["main.rs", "Visual Studio Code"], ["Design review", "Zoom"], ["Kitchen, view from the door", "SketchUp"], ["Untitled", "Notepad"], ["Team", "Slack"]];
let seed = +(P.get("seed") ?? 7);
const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const W = innerWidth, H = innerHeight, top = 34, foot = 80; // foot: as shelf() in app/src/windows_ui.rs
const some = (count, from, away = 0) => Array.from({ length: count + away }, (_, i) => {
  const [title, app_name] = names[i % names.length], minimized = i >= count, max = i === 0 && P.has("max");
  const w = max ? W : W * (.32 + random() * .34), h = max ? H - top - foot : H * (.34 + random() * .34);
  return { hwnd: from + i, title, app_name, target: `C:\\Apps\\${app_name}.exe`, minimized, x: max ? 0 : random() * (W - w), y: max ? top : top + random() * (H - top - foot - h), w: minimized ? 0 : w, h: minimized ? 0 : h };
});
let windows = some(n, 100, min);
if (mac) [{ x: 260, y: 36, w: 1082, h: 716 }, { x: 24, y: 60, w: 740, h: 690 }].forEach((at, i) => Object.assign(windows[i], at));

const ground = document.createElement("div");
ground.style.cssText = `position:fixed;inset:0;z-index:-1;background:${P.has("wall") ? P.get("wall") : ""}`;
document.body.prepend(ground);
if (P.has("wall")) { const real = window.Image, c = document.createElement("canvas"); c.width = c.height = 8; const x = c.getContext("2d"); x.fillStyle = P.get("wall"); x.fillRect(0, 0, 8, 8); const u = c.toDataURL(); window.Image = function () { const i = new real(); Object.defineProperty(i, "src", { set: (v) => i.setAttribute("src", v === "/__wall.jpg" ? u : v) }); return i; }; }
const sheets = new Map(), tones = ["#d9dade", "#f4f4f5", "#e9e9ec", "#46484e", "#ffffff", "#2f3136"];
const put = (e, s) => { e.style.left = `${s.x}px`; e.style.top = `${s.y}px`; e.style.width = `${s.w}px`; e.style.height = `${s.h}px`; };
const face = (hwnd) => { const t = tones[hwnd % tones.length]; return `linear-gradient(90deg,rgb(120 120 128/.16) 0 24%,transparent 24%),linear-gradient(rgb(120 120 128/.14) 0 9%,transparent 9%),${t}`; };
for (const w of windows.filter((x) => !x.minimized).reverse()) {
  const e = document.createElement("div");
  e.style.cssText = `position:absolute;forced-color-adjust:none;border-radius:10px;background:${face(w.hwnd)};transition:all 280ms cubic-bezier(.33,1,.68,1)`;
  put(e, w); ground.append(e); sheets.set(w.hwnd, e);
}
const desk = document.createElement("div");
desk.style.cssText = `position:absolute;background:${P.get("wall") ?? "url(/__wall.jpg) center/cover"};opacity:0;transition:opacity 280ms`;
ground.append(desk); sheets.set(0, desk);
if (P.has("dock")) { const f = document.createElement("iframe"); f.src = `dock.html?f=1&theme=${P.get("theme") ?? "dark"}`; f.tabIndex = -1; f.style.cssText = "position:fixed;left:0;right:0;bottom:0;width:100%;height:120px;clip-path:inset(40px 0 0);border:0;z-index:9;pointer-events:none"; document.body.append(f); }

const area = { x: 0, y: top, w: W, h: H - top - foot }, screen = { w: W, h: H };
const desks = Array.from({ length: +(P.get("desks") ?? (mac ? 4 : 1)) }, (_, i) => ({ id: "d" + i, name: i === 2 ? "Drawings" : `Desktop ${i + 1}`, now: i === 0, windows: i ? some(1 + i % 3, 1000 * i) : [] }));
let turn = 1, open = true;
const state = () => open ? { open, turn, windows, area, screen, desks } : { open, turn, windows: [] };
const tell = () => { turn++; emitMock("mission-changed", state()); };
samples.mission_state = state;
samples.mission_place = ({ slots }) => {
  (window.__placed ??= []).push(slots);
  for (const s of slots) { const e = sheets.get(s.hwnd); if (!e) continue; put(e, s); e.style.opacity = 1; e.style.borderRadius = `${Math.min(10, Math.min(s.w, s.h) * .05)}px`; }
  return null;
};
const gone = () => { open = false; for (const w of windows) if (sheets.has(w.hwnd)) put(sheets.get(w.hwnd), w); desk.style.opacity = 0; tell(); return null; };
samples.mission_close = ({ hwnd }) => { (window.__closed ??= []).push(hwnd); return gone(); };
samples.mission_desk = ({ id }) => { (window.__desks ??= []).push(id); return gone(); };
samples.mission_shot = async ({ hwnd }) => {
  if (P.has("noshots")) throw "That window has no picture.";
  const c = document.createElement("canvas"), x = c.getContext("2d"); c.width = 320; c.height = 200;
  x.fillStyle = tones[hwnd % tones.length]; x.fillRect(0, 0, 320, 200); x.fillStyle = "rgb(120 120 128/.3)"; x.fillRect(0, 0, 77, 200); x.fillRect(0, 0, 320, 18);
  for (let i = 0; i < 9; i++) x.fillRect(96, 34 + 18 * i, 60 + (hwnd * 37 + i * 53) % 140, 6);
  return (await new Promise((r) => c.toBlob(r))).arrayBuffer();
};
samples.window_action = ({ hwnd }) => { windows = windows.filter((w) => w.hwnd !== hwnd); sheets.get(hwnd)?.remove(); tell(); return null; };

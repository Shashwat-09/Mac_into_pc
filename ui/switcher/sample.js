// Sample answers for a browser. ?n= apps, ?at= the chosen one, ?long: a long name, ?letters: no icons.
import { emitMock, samples } from "../bridge.js";
import { mockGlass } from "../popup.js";

const P = new URLSearchParams(location.search);
const names = ["Revit", "Chrome", "Finder", "Word", "Spotify", "Terminal", "Mail", "Calendar", "Notes", "Photos", "Figma", "Slack", "Excel", "Music", "Maps", "Zoom", "Paint", "Clock", "Weather", "Blender", "AutoCAD", "SketchUp", "Discord", "Teams", "Store", "Xbox", "Tips", "Camera", "Edge", "OneNote"];
const make = (name, i) => ({ name, target: P.has("letters") ? "" : `C:\\Apps\\${name}.exe`, hwnds: [100 + i] });
const apps = names.slice(0, +(P.get("n") ?? 7)).map(make);
let at = Math.min(+(P.get("at") ?? 1), apps.length - 1), glass = null;
if (P.has("long")) apps[at].name = "Visual Studio Code Insiders";

// As measure() in app/src/switcher.rs. The page fills the window, less 30 at both sides.
const least = (v) => Math.floor(v * devicePixelRatio + 1e-6) / devicePixelRatio, much = Math.min(1, Math.max(40 / 128, (innerWidth - 60) / (apps.length * 134 - 6 + 48)));
const size = { icon: least(128 * much), gap: least(6 * much), side: least(24 * much), over: least(23 * much) };
const state = () => ({ open: true, at, apps: structuredClone(apps), ...size, glass });
const tell = () => emitMock("switcher-changed", state());
samples.switcher_state = async () => { glass ??= await mockGlass(document.getElementById("sheet")); return state(); };
samples.switcher_pick = (a) => { at = a.at; (window.__picks ??= []).push(a); return null; };

/** What the keys do in the app, for trying it here: sample.next(), sample.quit() and so on. */
window.sample = {
  next(back = false) { at = (at + (back ? apps.length - 1 : 1)) % apps.length; tell(); },
  quit() { apps.splice(at, 1); at = Math.min(at, apps.length - 1); tell(); },
  add(name) { apps.push(make(name, apps.length)); tell(); },
  shut() { emitMock("switcher-changed", { open: false, at: 0, apps: [], ...size, glass: null }); },
  open: tell,
};

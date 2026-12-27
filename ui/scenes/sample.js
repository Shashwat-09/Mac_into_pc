// Sample answers for wallpaper.html and saver.html. Switches: what=scene:bay|film|picture|, still, scene=wallpaper|scene:dunes,
// locale=en-IN, at=20 (second), hour=15, now=9:41 or 2026-09-10T08:52, locks, battery=82|none, charging, name=Sam, h24.
// The lock screen: mode=lock, ask=asking|refused|locking, here=1, music=0|1, notes=0|1|3, safe, stuck, nohello, long (names), nopicture. Keys and clicks act as in Mac_into_pc.
import { samples, emitMock } from "../bridge.js";
const P = new URLSearchParams(location.search), num = (k) => P.has(k) ? +P.get(k) : undefined;
const extra = { at: num("at"), hour: num("hour") };
window.__wall ??= { what: P.get("what") ?? "scene:dunes", v: 1, moving: !P.has("still"), why: P.has("still") ? "covered" : "" };
window.__saver ??= { on: !P.has("off"), name: P.get("name") ?? "Sam", locks: P.has("locks"), battery: P.get("battery") === "none" ? null : +(P.get("battery") ?? 82), charging: P.has("charging"), scene: P.get("scene") ?? "wallpaper", v: 1, now: P.get("now") ?? undefined, locale: P.get("locale") ?? undefined };
// A face of our own for the picture of the user.
const FACE = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96"><rect width="96" height="96" fill="#f3d9b8"/><circle cx="48" cy="40" r="19" fill="#8a5a3c"/><path d="M12 96c2-24 18-34 36-34s34 10 36 34z" fill="#3f6f8f"/><path d="M28 38c0-16 9-22 20-22s20 6 20 22c-6-9-12-11-20-11s-14 2-20 11z" fill="#2d2326"/></svg>');
const LONG = P.has("long"), counts = [["WhatsApp", 3], [LONG ? "The Weather and Travel Companion for Windows" : "Mail", 1], ["Calendar", LONG ? 128 : 2]].map(([app, count]) => ({ app, app_id: app, count }));
Object.assign(window.__saver, { mode: P.get("mode") ?? "saver", ask: P.get("ask") ?? "", here: P.get("here") === "1", safe: P.has("safe"), stuck: P.has("stuck"), hello: !P.has("nohello"), picture: P.has("nopicture") ? null : FACE, music: P.get("music") !== "0", notes: counts.slice(0, +(P.get("notes") ?? 3)) }, LONG && { name: "Alexandrina Featherstonehaugh-Montgomery" });
/** What the page told Rust, and a small Rust that answers. */
const told = window.__told = [], change = (v) => { Object.assign(window.__saver, v); emitMock("saver-changed", samples.saver_state()); };
let knock = 0;
samples.lock_do = (a) => {
  told.push({ ...a, ms: performance.now() });
  const s = window.__saver;
  if (a.what === "windows" || (a.what === "key" && !s.here && !s.safe)) setTimeout(change, 60, s.safe ? { on: false } : { ask: "locking" });
  else if (a.what === "key" && s.safe && knock) setTimeout(change, 60, { on: false });
  else if (a.what === "key") { knock = 1; if (s.here) setTimeout(change, 60, { ask: "asking" }); }
};
samples.wallpaper_state = () => ({ ...window.__wall, ...extra });
samples.saver_state = () => ({ ...window.__saver, ...extra });

// Widgets: what all of them share. A face (faces/*.js) draws one kind; who shows it (the desktop, Notification Center, the gallery)
// calls mount(). Data comes from one hub, so ten widgets ask once. Nothing runs while nobody can see it.
import { call, on, sharp } from "../bridge.js";
import { el, ic, setText, quiet, KEEP } from "../panel/parts.js";
export { el, ic, setText, quiet, KEEP };

/** Css px. A widget is one, two by one, or two by two small ones, 16 apart. */
export const GAP = 16, SIZE = { s: [164, 164], m: [344, 164], l: [344, 344] }, SIZE_NAME = { s: "Small", m: "Medium", l: "Large" };

// ---------- the kinds ----------
/** A finished app icon is a tile of 103 in a picture of 128. Makes the picture so large that the tile is `tile` wide, in whole pixels of the
 *  screen, and says for which size to ask. */
export function tiled(img, tile) {
  const n = sharp(tile * 128 / 103), wide = n / devicePixelRatio;
  Object.assign(img.style, { width: wide + "px", height: wide + "px", margin: (tile - wide) / 2 + "px" });
  return n;
}
/** kind -> { kind, name, says, sizes, needs?, options?, start?, make }. Filled by all.js. */
export const kinds = new Map();
export const add = (...faces) => { for (const f of faces) kinds.set(f.kind, f); };

// ---------- the hub ----------
/** settings, weather (null: no place chosen or no answer), status, reminders, devices, disks, screen, rates (null: no answer yet), seen. Read only. */
export const data = { settings: {}, weather: null, status: null, reminders: [], devices: [], disks: [], screen: null, rates: null, seen: true };
const ears = new Map();   // what -> functions
const hear = (what, fn) => { (ears.get(what) ?? ears.set(what, new Set()).get(what)).add(fn); return () => ears.get(what).delete(fn); };
const tell = (what) => { for (const fn of [...(ears.get(what) ?? [])]) try { fn(data[what]); } catch (e) { console.error("widget", what, e); } };
const put = (what, v) => { if (v === KEEP || v === undefined) return; data[what] = v; tell(what); };
/** Asked again every few minutes while a widget that needs it is there and can be seen. */
const ASKED = { devices: ["widget_devices", 120_000], disks: ["widget_disks", 300_000], screen: ["widget_screen_time", 60_000], rates: ["widget_rates", 3_600_000] };
const wanted = new Map();   // what -> { n, timer, last }
async function ask(what) {
  const w = wanted.get(what), [name, ms] = ASKED[what]; clearTimeout(w.timer);
  if (!w.n || !data.seen) return;
  if (Date.now() - w.last >= ms - 1000) { w.last = Date.now(); put(what, await quiet(name)); }
  clearTimeout(w.timer); if (w.n && data.seen) w.timer = setTimeout(() => ask(what), ms);
}
function want(what) {
  const w = wanted.get(what) ?? wanted.set(what, { n: 0, timer: 0, last: 0 }).get(what); w.n++; ask(what);
  return () => { if (!--w.n) clearTimeout(w.timer); };
}
let begun = null;
/** Once for each page, before the first mount(). Ends when the first answers are there. */
export const begin = () => begun ??= (async () => {
  for (const [event, what] of [["settings-changed", "settings"], ["weather-changed", "weather"], ["status-changed", "status"], ["reminders-changed", "reminders"]]) on(event, (v) => put(what, v));
  on("widgets-seen", (d) => see(!!d?.seen));
  const all = await Promise.all(["get_settings", "weather_now", "status"].map((n) => quiet(n)));
  put("settings", all[0]); put("weather", all[1]); put("status", all[2]);
})();
/** Whether anybody can see the widgets of this page: clocks stand still and nothing is asked while not. */
export function see(yes) { if (data.seen === yes) return; data.seen = yes; tell("seen"); beat(); if (yes) for (const what of wanted.keys()) ask(what); }

// ---------- one clock for all ----------
const beats = { second: new Set(), minute: new Set() }; let pulse = 0, last = 0;   // last: the minute told, so that a busy page skips none
function beat() {
  clearTimeout(pulse); if (!data.seen || !(beats.second.size + beats.minute.size)) return;
  const step = beats.second.size ? 1000 : 60_000; pulse = setTimeout(() => { const d = new Date(); for (const f of [...beats.second]) f(d); if (last !== (last = Math.floor(d / 60_000))) for (const f of [...beats.minute]) f(d); beat(); }, step + 15 - Date.now() % step);
}
hear("seen", (yes) => { if (yes) { const d = new Date(); for (const s of Object.values(beats)) for (const f of [...s]) f(d); } });

/** The moment of all previews: today at 10:09:30, when the hands of a clock stand well. on: so many days later. */
function sampleTime(on = 0) { const d = new Date(); d.setDate(d.getDate() + on); d.setHours(10, 9, 30, 0); return d; }
/** Its day as "2026-12-24", for the samples of the faces. */
export function sampleDay(on = 0) { const d = sampleTime(on); return [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-"); }

// ---------- one widget ----------
const HOST = ["mono", "flat"];   // classes of whoever shows the card; those of a face go when it is built anew
/** item: { id, kind, size, place, x, y, opt }. env: { preview, side, save(id, patch), act(call, sentence) }.
 *  preview: a picture in the gallery, with sample content, no clicks, no timers. side: in Notification Center.
 *  Gives { node, item, set(item), stop() }. */
export function mount(item, env = {}) {
  const face = kinds.get(item.kind), node = el("article", { class: "w", "data-kind": item.kind, "data-size": item.size }), ends = []; let made = null, now = item;
  const drop = () => { made?.stop?.(); made = null; for (const e of ends.splice(0)) e(); };
  function build() {
    drop(); node.className = ["w", ...HOST.filter((c) => node.classList.contains(c))].join(" "); node.dataset.size = now.size; node.setAttribute("aria-label", `${face?.name ?? "Unknown"} widget`);
    if (!face) return node.replaceChildren(el("p", { class: "w-none" }, "This widget belongs to a newer Mac_into_pc."));
    const ctx = {
      id: now.id, size: now.size, opt: { ...face.start, ...now.opt }, preview: !!env.preview, side: !!env.side, node, data,
      /** fn(value) now and at each change of data[what]. */
      on: (what, fn) => { if (!env.preview) ends.push(hear(what, fn)); fn(data[what]); },
      /** fn(Date) now and at each full "second" or "minute". Gives what ends it. */
      every: (step, fn) => { let end = () => {}; fn(env.preview ? sampleTime() : new Date()); if (!env.preview) { beats[step].add(fn); beat(); ends.push(end = () => { if (beats[step].delete(fn)) beat(); }); } return end; },
      save: (patch) => env.save?.(now.id, patch),
      /** A command; when it fails, one sentence is shown. True when it worked. got(answer) */
      act: async (sentence, name, args, got) => { if (env.preview) return false; try { const a = await call(name, args); got?.(a); return true; } catch (e) { env.say?.(typeof e === "string" && e && e.length < 91 ? e : sentence); return false; } },
      again: () => build(),
      /** Opens the options of this widget. Not there where whoever shows the card cannot do that. */
      ...(env.options && !env.preview ? { options: () => env.options(now.id) } : {}),
    };
    if (!env.preview) for (const what of face.needs ?? []) ends.push(want(what));
    try { made = face.make(ctx); node.replaceChildren(...[made.node].flat()); } catch (e) { console.error("widget", now.kind, e); node.replaceChildren(el("p", { class: "w-none" }, `${face.name} cannot be shown right now.`)); }
    if (env.preview) node.inert = true;
  }
  build();
  return { node, get item() { return now; }, set(i) { const same = i.size === now.size && JSON.stringify(i.opt) === JSON.stringify(now.opt); now = i; if (!same && !made?.keep?.(i)) build(); }, stop: drop };
}

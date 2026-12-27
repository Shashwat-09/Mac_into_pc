// The time: here or in one city as a dial or in figures, and in four cities side by side. Time zones come from Intl.
import { el, setText } from "../kit.js";

const DAWN = 6, DUSK = 18, DIALS = 4, UNKNOWN = "–";
const forms = new Map();   // zone -> its formatter, null when nobody knows the zone
/** The wall clock of a zone: { y, m: 1 to 12, d, h, min }. Null when the zone is not known. */
export function timeIn(zone, date) {
  if (!forms.has(zone)) {
    let f = null; try { if (zone) f = new Intl.DateTimeFormat("en-US", { timeZone: zone, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric" }); } catch { /* not a zone */ }
    forms.set(zone, f);
  }
  const f = forms.get(zone); if (!f) return null;
  const p = {}; for (const { type, value } of f.formatToParts(date)) p[type] = +value;
  return { y: p.year, m: p.month, d: p.day, h: p.hour, min: p.minute };
}
const timeHere = (d) => ({ y: d.getFullYear(), m: d.getMonth() + 1, d: d.getDate(), h: d.getHours(), min: d.getMinutes() });
const dayNo = (t) => Date.UTC(t.y, t.m - 1, t.d) / 864e5, minutes = (t) => (dayNo(t) * 24 + t.h) * 60 + t.min;
const words = (t, o) => new Date(t.y, t.m - 1, t.d).toLocaleDateString("en-US", o), two = (n) => String(n).padStart(2, "0");
/** ["9:41", "AM"], or ["09:41", ""] with 24 hours. */
export const figures = (h, min, h24) => h24 ? [`${two(h)}:${two(min)}`, ""] : [`${h % 12 || 12}:${two(min)}`, h < 12 ? "AM" : "PM"];
const said = (t, h24) => figures(t.h, t.min, h24).join(" ").trim();
/** Seen from here. More than a day apart (it happens for one hour between the outermost zones) the day has its name. */
const dayWord = (t, here) => ["Yesterday", "Today", "Tomorrow"][dayNo(t) - dayNo(here) + 1] ?? words(t, { weekday: "long" });

const homeZone = () => new Intl.DateTimeFormat().resolvedOptions().timeZone;
/** Cities whose zone goes by an old name or by a city that fewer people look for. */
const KNOWN = { Calcutta: "Mumbai", Kolkata: "Mumbai", Saigon: "Ho Chi Minh City", Katmandu: "Kathmandu", Rangoon: "Yangon", Kiev: "Kyiv", Godthab: "Nuuk", Faeroe: "Faroe" };
const cityOf = (zone) => { if (!zone || /^(Etc|UTC|GMT)\b/.test(zone)) return "Local Time"; const n = zone.split("/").pop().replaceAll("_", " "); return KNOWN[n] ?? n; };

// ---------- a dial ----------
const svg = (tag, props, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
/** wide: css px. numbers: those with figures, at `ring` from the middle. marks: [class, how many, length, but not each nth, from the rim]. The hands are boxes of their own over the drawing:
 *  turning them is a transform and lays nothing out. */
function dial(wide, numbers, ring, marks, second = false) {
  const c = wide / 2, at = (part, r) => { const a = part * 2 * Math.PI; return `${(c + r * Math.sin(a)).toFixed(2)} ${(c - r * Math.cos(a)).toFixed(2)}`; };
  const ticks = (n, from, to, skip = 0) => Array.from({ length: n }, (_, i) => skip && i % skip === 0 ? "" : `M${at(i / n, from)}L${at(i / n, to)}`).join("");
  const hand = (cls) => el("i", { class: "wt-hand wt-" + cls }), h = hand("h"), m = hand("m"), s = second ? hand("s") : null;
  const node = el("div", { class: "wt-dial" }, svg("svg", { viewBox: `0 0 ${wide} ${wide}`, "aria-hidden": "true" }, svg("circle", { class: "wt-plate", cx: c, cy: c, r: c - .5 }),
    ...marks.map(([cls, n, len, skip, rim = 3.5]) => svg("path", { class: cls, d: ticks(n, c - rim, c - rim - len, skip) })),
    ...numbers.map((n) => { const [x, y] = at(n / 12, ring).split(" "); return svg("text", { x, y, dy: ".36em" }, String(n)); })), h, m, ...(s ? [s] : []), el("i", { class: "wt-pin" }));
  const turn = (n, deg) => { n.style.transform = `rotate(${deg}deg)`; };
  return { node, second: s && ((n) => turn(s, n * 6)), set(t) { node.classList.toggle("wt-lost", !t); if (t) { turn(h, t.h % 12 * 30 + t.min / 2); turn(m, t.min * 6); } } };
}

// ---------- one clock ----------
export const clock = {
  kind: "clock", name: "Clock", says: "The time here or in a city of your choice.", sizes: ["s"], start: { style: "analog", city: null },
  options: [{ key: "city", label: "City", type: "city" }, { key: "style", label: "Style", type: "choice", choices: [["analog", "Analog"], ["numerals", "Numerals"], ["digital", "Digital"]] }],
  make(ctx) {
    const city = ctx.opt.city?.name ? ctx.opt.city : null, digital = ctx.opt.style === "digital", calm = matchMedia("(prefers-reduced-motion: reduce)");
    const name = el("b", { class: "wt-place", dir: "auto" }, city?.name ?? "");
    let node, show, beat = null;
    if (digital) {
      const half = el("span", { class: "wt-half" }), time = el("b", { class: "wt-time" }), day = el("span"), date = el("span");
      node = el("div", { class: "wt-figures", role: "img" }, el("div", { class: "wt-over" }, ...(city ? [name] : [day]), half), time, el("div", { class: "wt-under" }, ...(city ? [day] : []), date));
      show = (t, h24) => {
        const [a, b] = t ? figures(t.h, t.min, h24) : [UNKNOWN, ""]; setText(time, a); setText(half, b);
        setText(day, t ? words(t, { weekday: "long" }) : "Time not known"); setText(date, t ? words(t, { month: "long", day: "numeric" }) : "");
      };
    } else {
      const d = ctx.opt.style === "numerals" ? dial(140, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 52, [["wt-tick", 60, 3, 5], ["wt-tick wt-five", 12, 5]], !calm.matches) : dial(140, [], 0, [["wt-bold", 12, 12.3, 0, 7]], !calm.matches);
      if (city) d.node.firstChild.after(name);
      node = el("div", { class: "wt-one", role: "img" }, d.node); show = (t) => { d.set(t); setText(name, city ? city.name + (t ? "" : " " + UNKNOWN) : ""); }; beat = d.second;
    }
    let now = null, minute = 0;
    function tell() {
      const here = timeHere(now), t = city ? timeIn(city.zone, now) : here, h24 = ctx.data.settings.clock24;
      show(t, h24);
      node.setAttribute("aria-label", (city ? city.name + ": " : "") + (t ? `${said(t, h24)}, ${city && dayNo(t) !== dayNo(here) ? dayWord(t, here).toLowerCase() + ", " : ""}${words(t, { weekday: "long", month: "long", day: "numeric" })}` : "the time is not known"));
    }
    // Each second only one hand is turned; all else waits for the next minute, whichever second brings it.
    ctx.every(beat ? "second" : "minute", (d) => { now = d; beat?.(d.getSeconds()); const m = Math.floor(d / 6e4); if (m !== minute) { minute = m; tell(); } });
    ctx.on("settings", tell);
    calm.addEventListener("change", ctx.again);
    return { node, stop: () => calm.removeEventListener("change", ctx.again) };
  },
};

// ---------- four cities ----------
const apart = (min) => { const a = Math.abs(min), h = Math.floor(a / 60), m = a % 60; return [min && (min < 0 ? "−" : "+") + h + (m ? ":" + two(m) : "") || "0", min ? [h && `${h} hour${h === 1 ? "" : "s"}`, m && `${m} minutes`].filter(Boolean).join(" ") + (min < 0 ? " behind" : " ahead") : "same time as here"]; };
export const world = {
  kind: "world", name: "World Clock", says: "The time in four cities, and how far they are from yours.", sizes: ["m"],
  options: [{ key: "cities", label: "Cities", type: "cities" }],
  // `here`: this PC, wherever it is. Its name and zone are only what the list of cities shows at the start.
  start: { cities: [{ name: cityOf(homeZone()), zone: homeZone(), here: true }, { name: "London", zone: "Europe/London" }, { name: "New York", zone: "America/New_York" }, { name: "Tokyo", zone: "Asia/Tokyo" }] },
  make(ctx) {
    const chosen = (Array.isArray(ctx.opt.cities) ? ctx.opt.cities : []).filter((c) => c?.name || c?.here).slice(0, DIALS), cities = chosen.length ? chosen : world.start.cities;
    const all = cities.map((c) => {
      const d = dial(60, [12, 3, 6, 9], 19.5, [["wt-tick", 12, 2.5]]), name = el("b", { class: "wt-place", dir: "auto" }), day = el("span"), diff = el("span");
      return { c, d, name, day, diff, node: el("div", { class: "wt-city", role: "img" }, d.node, name, day, diff) };
    });
    let now = null;
    function tell() {
      const here = timeHere(now), h24 = ctx.data.settings.clock24;
      for (const { c, d, name, day, diff, node } of all) {
        const t = c.here ? here : timeIn(c.zone, now), called = c.here ? cityOf(homeZone()) : c.name, light = t && t.h >= DAWN && t.h < DUSK;
        d.set(t); node.classList.toggle("wt-night", !!t && !light); setText(name, called);
        const [short, long] = t ? apart(minutes(t) - minutes(here)) : [];
        setText(day, t ? dayWord(t, here) : UNKNOWN); setText(diff, t ? short + " HRS" : "");
        node.setAttribute("aria-label", t ? `${called}: ${said(t, h24)}, ${dayWord(t, here).toLowerCase()}, ${light ? "day" : "night"}, ${long}` : `${called}: the time is not known`);
      }
    }
    ctx.every("minute", (d) => { now = d; tell(); }); ctx.on("settings", tell);
    return { node: el("div", { class: "wt-cities" }, ...all.map((a) => a.node)) };
  },
};

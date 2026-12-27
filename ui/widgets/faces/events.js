// Up Next: what is still to come today and on the next days, from one or two calendars whose private address the person gives.
import { call } from "../../bridge.js";
import { el, ic, setText } from "../kit.js";
import { between, parse } from "../ics.js";
import { opener } from "./calendar.js";
import { figures } from "./clock.js";

const MIN = 60_000, AGAIN = 15, OLD_MS = 3 * 3600_000, AHEAD = 14;
const UNREAD = "The calendar cannot be read right now.";
/** So long may a sentence at the foot be; a longer one is told as UNREAD. */
const FOOT = { s: 44, m: 56, l: 110 };
/** Heights as events.css has them: a line of an event and what is around its lines, one of a whole day, the space between, a heading with
 *  its space, a foot; the room in a column of the small and medium card (`day`: under the date), and in the large one. */
const H = { line: 12.5, pad: 3, whole: 16, gap: 5, head: 19, foot: 18, day: 74, column: 128, none: 24, days: 8, l: 310 };
const words = (d, o) => d.toLocaleDateString("en-US", o), midnight = (d, n = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);

// ---------- the calendars: one answer for all widgets with the same address ----------
const calendars = new Map();   // address -> { name, events (null: none yet), at, why, last, fails, asking, ears, day, found }
function follow(source, fn) {
  const c = calendars.get(source) ?? { name: "", events: null, at: 0, why: "", last: 0, fails: 0, asking: false, ears: new Set(), day: 0, found: [] };
  calendars.set(source, c); c.ears.add(fn);
  // Not at once: a card that is built anew takes the same one again.
  return { c, source, end() { c.ears.delete(fn); queueMicrotask(() => { if (!c.ears.size && calendars.get(source) === c) calendars.delete(source); }); } };
}
/** The address is a secret: a sentence that names one is not shown. */
/** Told each minute; asks when it is time. After a failure sooner: 2, 4, 8 minutes. */
async function ask({ c, source }) {
  const now = Date.now(); if (c.asking || Math.abs(now - c.last) < Math.min(AGAIN, c.fails ? 2 ** c.fails : AGAIN) * MIN - 1000) return;
  c.asking = true; c.last = now;
  try {
    const a = await call("widget_calendar", { source });
    if (!c.events || a.at !== c.at) { if (!/BEGIN:VCALENDAR/i.test(a.text)) throw "This address does not give a calendar."; const p = parse(a.text); c.name = p.name; c.events = p.events; c.at = a.at; c.day = 0; }
    c.why = ""; c.fails = 0;
  } catch (e) { if (typeof e !== "string") console.error("calendar", e?.name ?? "no answer"); c.why = typeof e === "string" && e.trim() && e.length < 161 && !/:\/\/|webcal:/i.test(e) ? e.trim() : UNREAD; c.fails++; }
  c.asking = false; for (const fn of [...c.ears]) fn();
}
/** Its appointments from today on, looked up once a day and after each answer. */
function ahead(c, now) {
  const day = +midnight(now); if (c.day !== day) { c.day = day; c.found = c.events ? between(c.events, day, +midnight(now, AHEAD)) : []; } return c.found;
}

// ---------- the gallery ----------
const SAMPLE = [[0, 9.5, 11, "Site Visit", "Ring Road"], [0, 11.5, 12, "Call with Sam", ""], [0, 15, 15.75, "Dentist", "Station Street 4", 1], [1, 0, 24, "Permit Drawings Due", ""], [1, 10, 11, "Team Meeting", "Office"], [2, 13, 14, "Lunch with Sam", "Garden Café", 1], [3, 8, 9.5, "Door Samples Arrive", "Workshop"]];
const samples = (now) => [0, 1].map((n) => SAMPLE.filter((s) => (s[5] ?? 0) === n).map(([d, a, b, title, place]) => ({ uid: title, title, place, start: +midnight(now, d) + a * 60 * MIN, end: +midnight(now, d) + b * 60 * MIN, all: b === 24 })));

// ---------- what is on a day ----------
/** The part of each event that lies on the day `n` days from now, in the order of the card: whole days, then what runs now, then the rest. */
function onDay(lists, now, n, h24) {
  const a = +midnight(now, n), b = +midnight(now, n + 1), t = +now, clock = (ms) => { const d = new Date(ms); const [t, half] = figures(d.getHours(), d.getMinutes(), h24); return [half ? t.replace(":00", "") : t, half]; }, text = (ms) => clock(ms).join("");
  const out = [];
  lists.forEach((list, cal) => { for (const e of list) {
    const end = Math.max(e.end, e.start + MIN); if (e.start >= b || end <= a) continue;   // one without a length counts as a minute
    const whole = e.all || (e.start <= a && e.end >= b), runs = !n && !whole && e.start <= t && end > t; if (!whole && end <= t) continue;
    const begins = e.start >= a, ends = e.end <= b, [from, half] = clock(e.start), [to, half2] = clock(e.end);
    const when = whole ? "All Day" : runs ? ends && e.end > e.start ? ` until ${text(e.end)}` : "" : !begins ? `Until ${text(e.end)}` : !ends ? `From ${text(e.start)}` : e.end === e.start ? text(e.start) : `${half === half2 ? from : from + half}\u2009–\u2009${to}${half2}`;
    out.push({ title: e.title || "No Title", place: e.place, when, runs, cal, colour: e.colour, at: [whole ? 0 : runs ? 1 : 2, e.start] });
  } });
  return out.sort((x, y) => x.at[0] - y.at[0] || x.at[1] - y.at[1]);
}
/** As many as fit into `room`, whole days first, but those do not push out all that has a time. An event leaves out its place before it
 *  leaves out itself. { rows, rest: those without room, left: what is still free } */
function fit(list, room, line = false) {
  const whole = list.filter((e) => !e.at[0]), timed = list.filter((e) => e.at[0]), rows = [], had = new Set(), high = (e, place) => (e.at[0] ? H.pad + H.line * (place ? 3 : 2) : H.whole) + H.gap; let left = room + H.gap;
  const take = (e) => { for (const place of e.place && !line ? [true, false] : [false]) if (high(e, place) <= left) { left -= high(e, place); rows.push(line || place ? e : { ...e, place: "" }); had.add(e); return true; } return false; };
  const kept = timed.length ? high(timed[0], false) : 0; left -= kept; whole.every(take); left += kept; timed.every(take);
  return { rows, rest: list.filter((e) => !had.has(e)), left: left - H.gap };
}

export const events = {
  kind: "events", name: "Up Next", says: "The next appointments of a calendar you choose.", sizes: ["s", "m", "l"], start: { source: "", source2: "", allday: true },
  options: [
    { key: "source", label: "Calendar Address", type: "text", hide: true, hint: "The private address in iCal format from the settings of your calendar" },
    { key: "source2", label: "Second Calendar", type: "text", hide: true, hint: "The private address in iCal format from the settings of your calendar" },
    { key: "allday", label: "All-Day Events", type: "flag" },
  ],
  make(ctx) {
    const { size } = ctx, sources = ctx.preview ? [] : [...new Set([ctx.opt.source, ctx.opt.source2].map((s) => String(s ?? "").trim()).filter(Boolean))];
    const choose = ctx.options && !sources.length, open = opener(ctx, "today", "The calendar could not open.", () => { if (choose) ctx.options(); return choose; }), body = el("div", { class: "e-all" }), foot = el("p", { class: "e-foot", role: "status" });
    let now = null, shown = "", dead = false; const mine = sources.map((s) => follow(s, () => { if (!dead) draw(); }));
    const title = (c, i) => c.name || (i ? "Second Calendar" : "First Calendar");

    /** What to tell about answers that failed or are old. */
    function news() {
      const bad = mine.map(({ c }, i) => [c, i]).filter(([c]) => c.why), all = [...new Set(bad.map(([c]) => c.why))], known = mine.some(({ c }) => c.events);
      if (all.length) { const why = all[0], one = mine.length > 1 && bad.length === 1 ? `${title(...bad[0])}: ${why}` : why, room = known ? FOOT[size] : 90; return { known, foot: [one, why, UNREAD].find((s) => s.length <= room) ?? UNREAD }; }
      const at = Math.min(...mine.filter(({ c }) => c.events).map(({ c }) => c.at * 1000)), age = now - at; if (!(age > OLD_MS) || at === Infinity) return { known, foot: "" };
      const d = new Date(at); return { known, foot: "Updated " + (age < 864e5 ? figures(d.getHours(), d.getMinutes(), ctx.data.settings.clock24).join(" ").trim() : words(d, age < 6 * 864e5 ? { weekday: "long" } : { month: "short", day: "numeric" })) };
    }
    /** Everything the card says, as plain data: drawn again only when it says something else. */
    function view() {
      const h24 = ctx.data.settings.clock24, v = { weekday: words(now, { weekday: "long" }), day: String(now.getDate()), more: 0, none: "", parts: [], foot: "", two: ctx.preview || mine.length > 1 };
      if (!ctx.preview && !mine.length) return { ...v, empty: true };
      const { known, foot } = ctx.preview ? { known: true, foot: "" } : news(); v.foot = foot;
      if (!known) return { ...v, none: foot || "Reading the Calendar\u2026", foot: "" };
      const lists = (ctx.preview ? samples(now) : mine.map(({ c }) => ahead(c, now))).map((l) => ctx.opt.allday === false ? l.filter((e) => !e.all) : l);
      const today = onDay(lists, now, 0, h24), day = (n) => { const d = midnight(now, n); return { head: n === 0 ? "Today" : n === 1 ? "Tomorrow" : words(d, { weekday: "long" }), date: words(d, n < 2 ? { weekday: "long", month: "long", day: "numeric" } : { month: "long", day: "numeric" }) }; };
      if (!today.length) v.none = "No More Events Today";
      if (size !== "l") {
        const a = fit(today, H.day - (foot ? H.foot : 0)); v.parts.push({ rows: a.rows }); let rest = a.rest;
        if (size === "m") {
          const b = fit(rest, H.column); rest = b.rest; if (b.rows.length) v.parts.push({ rows: b.rows });
          // What is free after today belongs to tomorrow.
          if (!rest.length && b.left > H.head + H.gap) { const next = fit(onDay(lists, now, 1, h24), b.left - (b.rows.length ? H.gap + H.days : 0) - H.head); if (next.rows.length) v.parts.push({ head: "Tomorrow", rows: next.rows }); }
        }
        v.more = rest.length; return v;
      }
      let room = H.l - (foot ? H.foot : 0) - H.head;
      const first = fit(today, room, true); v.parts.push({ ...day(0), more: first.rest.length, rows: first.rows }); room = first.rows.length ? first.left : room - H.none;
      for (let n = 1; n < AHEAD && room > 0; n++) {
        const list = onDay(lists, now, n, h24); if (!list.length) continue; const f = fit(list, room - H.days - H.head, true); if (!f.rows.length) break;
        v.parts.push({ ...day(n), more: f.rest.length, rows: f.rows }); room = f.left;
      }
      if (!today.length && v.parts.length < 2) v.later = "Nothing in the next two weeks.";
      return v;
    }

    const more = (n) => n ? [el("span", { class: "e-more" }, `${n} more`)] : [];
    /** A box in the colour of its calendar: a bar beside the lines, or a disc before a whole day. */
    function row(e, two) {
      const whole = !e.at[0], n = el("li", { class: "e-row" + (whole ? " e-whole" : ""), "data-cal": e.cal }); if (e.colour && CSS.supports("color", e.colour)) n.style.setProperty("--own", e.colour);
      const when = [...e.runs ? [el("b", {}, "Now")] : [], ...e.when.split(/(?<=\d)([AP]M)/).map((t) => /^[AP]M$/.test(t) ? el("small", {}, t) : t)], place = e.place ? el("bdi", {}, e.place) : null;
      n.append(el("i", { class: "e-bar" }), el("b", { class: "e-name", dir: "auto" }, e.title),
        ...whole ? [el("span", { class: "sr" }, `, ${e.when}`, ...place ? [", ", place] : [])] : size === "l" ? [el("span", { class: "e-when" }, ...when, ...place ? [" · ", place] : [])] : [...place ? [el("span", { class: "e-when" }, place)] : [], el("span", { class: "e-when" }, ...when)],
        ...two && !ctx.preview ? [el("span", { class: "sr" }, title(mine[e.cal].c, e.cal))] : []);
      return n;
    }
    const none = (v) => el("p", { class: "e-none" }, v.none, ...v.later ? [el("span", {}, v.later)] : []);
    function part(p, v) {
      const list = el("ul", { class: "e-list", "aria-label": p.head ?? "Today" }, ...p.rows.map((e) => row(e, v.two)));
      return el("section", { class: "e-part" }, ...p.head ? [el("div", { class: "e-head" }, el("b", { class: p.head === "Today" ? "e-today" : null }, p.head), ...p.date ? [el("span", { class: "e-date" }, p.date)] : [], ...more(p.more))] : [], ...p.rows.length ? [list] : [none(v)]);
    }
    function draw() {
      const v = view(), key = JSON.stringify(v); if (key === shown) return; shown = key;
      open.setAttribute("aria-label", `Up Next. Today is ${words(now, { weekday: "long", month: "long", day: "numeric" })}. ${choose ? "Choose a Calendar" : "Open Today"}`);
      setText(foot, v.foot); foot.hidden = !v.foot;
      if (v.empty) return body.replaceChildren(el("div", { class: "e-empty" }, ic("calendar"), el("b", {}, "Choose a Calendar"), el("span", {}, choose ? "Click here and paste its address." : "Right-click, choose Edit and paste its address.")));
      const date = el("div", { class: "e-day" }, el("b", { class: "e-weekday" }, v.weekday), el("span", { class: "e-number" }, v.day), ...more(v.more));
      const parts = v.parts.map((p) => part(p, v));
      if (size === "l") return body.replaceChildren(el("div", { class: "e-parts" }, ...v.none && !v.parts.length ? [none(v)] : parts), foot);
      // The first events stand under the date, the next ones in the right half.
      const left = el("div", { class: "e-side" }, date, parts[0] ?? none(v), foot);
      body.replaceChildren(left, ...size === "m" ? [el("div", { class: "e-parts" }, ...parts.slice(1))] : []);
    }
    ctx.every("minute", (d) => { now = d; for (const m of mine) ask(m); draw(); }); ctx.on("settings", draw);
    return { node: [open, body], stop() { dead = true; for (const m of mine) m.end(); } };
  },
};

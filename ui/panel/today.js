// Today: the date, a clock, the month, and the weather in one line.
import { box, button, clothes, degrees, does, el, ic, KEEP, openNotes, quiet, setText, top } from "./parts.js";
import { weatherIcon, weatherName } from "../weather-icons.js";

// The words of Mac_into_pc are English. Only the first day of the week follows the user's language.
const words = (d, o) => d.toLocaleDateString("en-GB", o);
const month = (d) => words(d, { month: "long", year: "numeric" });
const day = (d, n = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
const sameDay = (a, b) => a.toDateString() === b.toDateString(), sameMonth = (a, b) => a.getMonth() === b.getMonth() && a.getFullYear() === b.getFullYear();
/** The same day n months on, or the last one of a shorter month. */
const months = (d, n) => new Date(d.getFullYear(), d.getMonth() + n, Math.min(d.getDate(), new Date(d.getFullYear(), d.getMonth() + n + 1, 0).getDate()));
/** 0 = Sunday, as in Date. */
function firstDay() {
  try { const l = new Intl.Locale(navigator.language); return ((l.getWeekInfo?.() ?? l.weekInfo)?.firstDay ?? 1) % 7; } catch { return 1; }
}
/** A clock with hands, and the same time in figures: the style shows one of them. */
function clock(ctx) {
  const make = (tag, props, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
  const hand = (cls, y) => make("line", { class: "tm-hand " + cls, x1: 50, y1: 50, x2: 50, y2: y }), two = (n) => String(n).padStart(2, "0");
  const h = hand("tm-h", 27), m = hand("tm-m", 14), ticks = Array.from({ length: 60 }, (_, i) => make("line", { class: i % 5 ? "tm-tick" : "tm-tick tm-five", x1: 50, x2: 50, y1: 5, y2: i % 5 ? 7 : 10, transform: `rotate(${i * 6} 50 50)` }));
  const digits = el("span", {}), half = el("small", {}), figures = el("b", { class: "num" }, digits, half);
  const node = el("button", { class: "tm " + box(ctx), title: "Open Clock", onclick: does("The clock could not open.", "launch", { target: "ms-clock:" }) },
    make("svg", { viewBox: "0 0 100 100", "aria-hidden": "true" }, make("circle", { class: "tm-face", cx: 50, cy: 50, r: 49 }), ...ticks, h, m, make("circle", { class: "tm-pin", cx: 50, cy: 50, r: 3 })), figures, el("span", { class: "cap" }, "Clock and Alarms"));
  let timer = 0;
  function tick() {
    const t = new Date(), H = t.getHours(), M = t.getMinutes();
    h.setAttribute("transform", `rotate(${H % 12 * 30 + M / 2} 50 50)`); m.setAttribute("transform", `rotate(${M * 6} 50 50)`);
    const short = !ctx.settings?.clock24;
    setText(digits, `${short ? H % 12 || 12 : two(H)}:${two(M)}`); setText(half, short ? (H < 12 ? " AM" : " PM") : "");
    node.setAttribute("aria-label", `${figures.textContent}, open Clock`);
    timer = setTimeout(tick, 60050 - t % 60000);
  }
  tick();
  return { node, stop: () => clearTimeout(timer) }; // called when the panel closes: no timer while it is hidden
}

export default async function today(ctx) {
  const first = await quiet("weather_now");
  const now = day(new Date()), start = firstDay(), seven = [0, 1, 2, 3, 4, 5, 6];
  let at = now; // the day that Tab leads to; its month is the one on show

  const name = el("h2", { class: "head", "aria-live": "polite" }), grid = el("div", { class: "month", role: "grid" });
  const arrow = (label, icon, n) => button(icon, label, () => { const d = months(at, n); go(sameMonth(d, now) ? now : d); });
  const home = el("button", { class: "btn", onclick: () => go(now, true) }, "Today");

  function go(d, focus = false) {
    at = d;
    const one = new Date(d.getFullYear(), d.getMonth(), 1), from = day(one, -((one.getDay() - start + 7) % 7));
    const row = (kids) => el("div", { role: "row" }, ...kids);
    const cell = (c) => {
      const its = sameDay(c, now), n = el("div", { class: "day num" + (sameMonth(c, d) ? "" : " other") + (its ? " now" : ""), role: "gridcell", tabindex: sameDay(c, d) ? "0" : "-1", "aria-current": its && "date", "aria-label": words(c, { weekday: "long", day: "numeric", month: "long", year: "numeric" }) }, String(c.getDate()));
      n.date = c;
      return n;
    };
    setText(name, month(d)); grid.setAttribute("aria-label", month(d));
    // Always six weeks, so that the sheet keeps its height from month to month.
    grid.replaceChildren(row(seven.map((i) => el("span", { class: "cap", role: "columnheader", "aria-label": words(day(from, i), { weekday: "long" }) }, words(day(from, i), { weekday: "short" })))),
      ...[0, 1, 2, 3, 4, 5].map((w) => row(seven.map((i) => cell(day(from, w * 7 + i))))));
    if (focus) grid.querySelector('[tabindex="0"]').focus();
    home.hidden = sameMonth(d, now);
  }
  // A day clicked with the mouse is where the keys go on from.
  grid.addEventListener("focusin", (e) => { if (!e.target.date) return; grid.querySelector('[tabindex="0"]').tabIndex = -1; e.target.tabIndex = 0; });
  function keys(e) {
    const d = grid.contains(document.activeElement) && document.activeElement.date;
    if (!d || e.ctrlKey || e.altKey) return false;
    const week = (d.getDay() - start + 7) % 7, by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7, Home: -week, End: 6 - week }[e.key];
    if (by != null) go(day(d, by), true);
    else if (e.key === "PageUp" || e.key === "PageDown") go(months(d, e.key === "PageUp" ? -1 : 1), true);
    else return false;
    return true;
  }

  const sky = el("button", { class: "sky-row " + box(ctx), onclick: () => ctx.go("weather") });
  function showSky(w) {
    if (w === KEEP) w = null;
    sky.replaceChildren(el("span", { class: "round" }, w ? weatherIcon(w.code, w.day, 20) : ic("cloud")),
      el("span", { class: "words" }, el("b", { class: "cut" }, w ? `${degrees(ctx, w.temp)}, ${weatherName(w.code, w.day)}` : "Weather"), el("span", { class: "cut" }, w ? w.place.name : "Choose a city")), ic("right"));
  }

  go(now); showSky(first);
  const time = clock(ctx), head = top(ctx, "today", "Today");
  if (!head.querySelector(".tools")) head.append(button("bell", "Notifications", openNotes));
  const node = el("div", { class: "col today" }, head,
    el("div", { class: "pair" }, el("div", { class: "tm-date " + box(ctx) }, el("span", {}, words(now, { weekday: "long" })), el("b", {}, words(now, { day: "numeric" })), el("span", { class: "cap" }, month(now))), time.node),
    el("section", { class: "cal " + box(ctx), "aria-label": "Calendar" }, el("div", { class: "turn" }, name, home, arrow("Previous Month", 0xE76B, -1), arrow("Next Month", "right", 1)), grid), sky);
  return { node, ...clothes(ctx), keys, stop: time.stop, events: {
    "weather-changed": showSky,
    "settings-changed": (s) => { if (["fahrenheit", "clock24"].some((k) => s[k] !== ctx.settings?.[k]) || !s.weather_place) ctx.again(); },
    "status-changed": () => { if (!sameDay(new Date(), now)) ctx.again(); }, // open over midnight
  } };
}

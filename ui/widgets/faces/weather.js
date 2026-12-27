// The weather of the chosen place: now, in the next hours, in five days. A click anywhere opens the weather panel.
import { live } from "../../bridge.js";
import { weatherIcon, weatherName } from "../../weather-icons.js";
import { el, sampleDay } from "../kit.js";
import { skySign } from "../sky.js";
import { opener } from "./calendar.js";
import { figures, timeIn } from "./clock.js";

const HOURS = 6, DAYS = 5, OLD_MS = 3 * 3600_000, DAY_MS = 864e5;
const two = (n) => String(n).padStart(2, "0"), samePlace = (a, b) => a.name === b.name && a.lat === b.lat && a.lon === b.lon;
const weekday = (date, how) => new Date(date + "T12:00").toLocaleDateString("en-US", { weekday: how });
/** What the gallery shows, whatever the weather is: today, 2:09 PM in that place. */
const sample = () => ({ place: { name: "Rajkot", region: "Gujarat, India", zone: "Asia/Kolkata" }, at: Date.parse(sampleDay() + "T08:39Z") / 1000, temp: 24, code: 2, day: true,
  hours: [[14, 24, 2], [15, 25, 2], [16, 25, 0], [17, 23, 1], [18, 21, 1], [19, 19, 0]].map(([h, temp, code]) => ({ time: `${sampleDay()}T${h}:00`, temp, code, day: h < 18 })),
  days: [[2, 27, 14], [0, 28, 13], [3, 26, 15], [61, 23, 16], [1, 25, 12]].map(([code, max, min], i) => ({ date: sampleDay(i), code, max, min })) });

/** From cold to hot, as light as the white of the bars' line needs. Only a help: place and length of a bar say the same. */
const HEAT = [[-10, 120, 170, 255], [2, 110, 205, 250], [12, 120, 225, 190], [20, 215, 225, 105], [27, 255, 205, 80], [35, 255, 150, 80], [43, 255, 110, 100]];
function heat(c) {
  const i = HEAT.findIndex(([t]) => t >= c), b = HEAT[i < 0 ? HEAT.length - 1 : i], a = HEAT[Math.max(0, (i < 0 ? HEAT.length : i) - 1)], k = b[0] === a[0] ? 0 : Math.min(1, (c - a[0]) / (b[0] - a[0]));
  return `rgb(${[1, 2, 3].map((n) => Math.round(a[n] + (b[n] - a[n]) * k)).join(" ")})`;
}

/** What is true at this moment. An old reading does not know what the sky does now: then the forecast for this hour speaks. */
function read(w, now) {
  const t = timeIn(w.place.zone, new Date(now)), hour = t ? `${t.y}-${two(t.m)}-${two(t.d)}T${two(t.h)}` : "", ahead = (w.hours ?? []).filter((h) => h.time.slice(0, 13) >= hour);
  const date = hour.slice(0, 10) || (w.hours?.[0]?.time ?? w.days?.[0]?.date ?? "").slice(0, 10), days = (w.days ?? []).filter((d) => d.date >= date);
  const at = w.at * 1000, old = now - at >= OLD_MS, sky = old && ahead[0] || w;
  return { old, at, date, hour, temp: sky.temp, code: sky.code, day: sky.day, hours: ahead.slice(0, HOURS), days: days.slice(0, DAYS), today: days.find((d) => d.date === date) };
}

export const weather = {
  kind: "weather", name: "Weather", says: "The weather now, in the next hours and days.", sizes: ["s", "m", "l"],
  make(ctx) {
    const open = opener(ctx, "weather", "The weather could not open."), body = el("div", { class: "wt-sky" }), hide = { "aria-hidden": "true" };
    const own = ctx.preview ? sample() : null; let shown = "";
    const time = () => ctx.preview || !live ? null : Date.now(); // the samples stand still
    function draw() {
      const s = ctx.data.settings, w = own ?? ctx.data.weather, place = ctx.preview || s.weather_place === undefined ? w?.place : s.weather_place;
      const there = w && place && samePlace(w.place, place), now = there ? time() ?? w.at * 1000 : 0, r = there && read(w, now);
      // Asked each minute: drawn again only for another hour, day, reading or setting.
      const key = JSON.stringify([place, r && [r.hour, r.old, r.old && Math.floor((now - r.at) / DAY_MS), w], s.fahrenheit, s.clock24]); if (key === shown) return; shown = key;
      ctx.node.dataset.sky = !r ? "none" : !r.day ? "night" : r.code > 2 ? "dull" : "fair";
      if (!r) {
        const [first, second] = place ? [place.name, "No answer yet"] : ["Weather", "Choose a Place"];
        open.setAttribute("aria-label", place ? `Weather in ${first}: no answer yet. Open Weather` : "Weather: Choose a Place");
        return body.replaceChildren(el("div", { class: "wt-empty", ...hide }, weatherIcon(2, true, 32), el("b", { class: "wt-cut", dir: "auto" }, first), el("span", {}, second)));
      }
      const title = (t) => t.replace(/\b[a-z](?=[a-z]{3})/g, (c) => c.toUpperCase()), num = (c) => Math.round(s.fahrenheit ? c * 1.8 + 32 : c), deg = (c) => `${num(c)}°`.replace("-", "−"), say = (c) => `${num(c) < 0 ? "minus " : ""}${Math.abs(num(c))}`;
      const name = weatherName(r.code, r.day), hour = (h) => +h.time.slice(11, 13), clock = (d) => figures(d.getHours(), d.getMinutes(), s.clock24).join(" ").trim();
      const age = now - r.at, at = new Date(r.at), read_at = !r.old ? "" : "Updated " + (age < DAY_MS ? clock(at) : at.toLocaleDateString("en-US", age < 6 * DAY_MS ? { weekday: "long" } : { month: "short", day: "numeric" }));
      const range = r.today ? [el("span", { class: "wt-range" }, el("span", {}, "H:" + deg(r.today.max)), " ", el("span", {}, "L:" + deg(r.today.min)))] : [];
      open.setAttribute("aria-label", `Weather in ${place.name}: ${say(r.temp)} degrees, ${name}${r.today ? `, high ${say(r.today.max)}, low ${say(r.today.min)}` : ""}${read_at && ". " + read_at}. Open Weather`);
      const head = el("div", { class: "wt-now", ...hide }, el("div", { class: "wt-where" }, el("b", { class: "wt-city wt-cut", dir: "auto" }, place.name), el("span", { class: "wt-temp" }, deg(r.temp))),
        el("div", { class: "wt-what" }, skySign(r.code, r.day, ctx.size === "s" ? 18 : 20), el("b", { class: "wt-words" }, read_at || title(name)), ...range));
      if (ctx.size === "s") return body.replaceChildren(head);

      const hours = el("div", { class: "wt-hours", role: "list", "aria-label": "Next Hours" }, ...r.hours.map((h, i) => {
        const n = hour(h), [code, day, temp] = i ? [h.code, h.day, h.temp] : [r.code, r.day, r.temp];
        return el("div", { role: "listitem" }, el("span", { class: "sr" }, `${i ? figures(n, 0, s.clock24).join(" ").trim() : "Now"}: ${say(temp)} degrees, ${weatherName(code, day)}`),
          el("span", { class: "wt-hour", ...hide }, s.clock24 ? two(n) : `${n % 12 || 12}\u2009${n < 12 ? "AM" : "PM"}`), skySign(code, day, 19), el("b", hide, deg(temp)));
      }));
      const parts = [head, r.hours.length ? hours : el("p", { class: "wt-later" }, "The next hours are not known yet.")];
      if (ctx.size === "l" && r.days.length) {
        const low = Math.min(...r.days.map((d) => d.min)), wide = Math.max(1, Math.max(...r.days.map((d) => d.max)) - low), part = (c) => Math.max(0, Math.min(100, (c - low) / wide * 100));
        parts.push(el("div", { class: "wt-days", role: "list", "aria-label": "Next Days" }, ...r.days.map((d) => {
          const its = d.date === r.date, bar = el("i", { class: "wt-bar" });
          bar.style.left = part(d.min) + "%"; bar.style.right = 100 - part(d.max) + "%"; bar.style.setProperty("--heat", [d.min, (d.min + d.max) / 2, d.max].map(heat).join(", "));
          const dot = its ? [el("i", { class: "wt-dot" })] : []; if (its) dot[0].style.left = part(Math.max(d.min, Math.min(d.max, r.temp))) + "%";
          return el("div", { class: "wt-row", role: "listitem" }, el("span", { class: "sr" }, `${its ? "Today" : weekday(d.date, "long")}: ${weatherName(d.code)}, low ${say(d.min)}, high ${say(d.max)}`),
            el("b", hide, its ? "Today" : weekday(d.date, "short")), skySign(d.code, true, 19), el("span", { class: "wt-low", ...hide }, deg(d.min)), el("span", { class: "wt-line", ...hide }, bar, ...dot), el("span", { class: "wt-high", ...hide }, deg(d.max)));
        })));
      }
      body.replaceChildren(...parts);
    }
    ctx.on("weather", draw); ctx.on("settings", draw); ctx.every("minute", draw);
    return { node: [open, body] };
  },
};

// The weather of one place that the user picked, or the way to pick it.
import { act, box, clothes, el, hush, ic, invoke, KEEP, quiet, say, top, why } from "./parts.js";
import { live } from "../bridge.js";
import { weatherIcon, weatherName } from "../weather-icons.js";

const LIKELY = 50, MAYBE = 20, WINDY = 35, HIGH_UV = 6, TYPING_MS = 300, LETTERS = 2, OLD_H = 3;
const samePlace = (a, b) => a === b || !!a && !!b && a.name === b.name && a.lat === b.lat && a.lon === b.lon;
const wet = (code) => code >= 51, snowy = (code) => code >= 71 && code <= 77 || code === 85 || code === 86;
const weekday = (date, how) => new Date(date + "T12:00").toLocaleDateString("en-GB", { weekday: how });
/** "2026-12-22T14": the hour it is at the place now. "" when its time zone is not known. */
function hourAt(zone, ms) {
  try { return new Date(ms).toLocaleString("sv-SE", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit" }).replace(" ", "T").slice(0, 13); } catch { return ""; }
}

/** The icon font has no wind: three strokes in the frame of our weather icons. */
function windIcon() {
  const svg = weatherIcon(3);
  svg.firstChild.setAttribute("d", "M3 9h10.5a2.75 2.75 0 1 0-2.6-3.6M3 13h15a2.75 2.75 0 1 1-2.6 3.6M3 17h7.5a2.25 2.25 0 1 1-2.1 3");
  return svg;
}

export default async function weather(ctx) {
  let [s, w] = await Promise.all([quiet("get_settings"), quiet("weather_now")]);
  const body = el("div", { class: "col" }), node = el("div", { class: "col wx-view" }, top(ctx, "weather", "Weather"), body);
  if (s === KEEP) { body.append(el("p", { class: "none " + box(ctx) }, "The weather is not available right now.")); return { node, ...clothes(ctx), events: { "settings-changed": () => ctx.again(), "weather-changed": () => ctx.again() } }; }

  const place = s.weather_place, deg = (c) => `${Math.round(s.fahrenheit ? c * 1.8 + 32 : c)}°`;
  /** Like the clock in the menu bar. Without minutes: a full hour. */
  const clock = (h, m) => s.clock24 ? `${String(h).padStart(2, "0")}:${String(m ?? 0).padStart(2, "0")}` : `${h % 12 || 12}${m == null ? "" : ":" + String(m).padStart(2, "0")} ${h < 12 ? "AM" : "PM"}`;
  const hourOf = (h) => clock(+h.time.slice(11, 13));
  let picking = false, stopFinding = () => {}, onKey = () => false;

  // ---------- the weather ----------
  // The hours from now on, the date at the place, and how old the reading is: set by show().
  let ahead = [], today = "", age = 0;
  const span = () => ahead.length >= 23 ? "24 hours" : ahead.length === 1 ? "hour" : `${ahead.length} hours`;
  function rain() {
    const at = (h) => hourOf(h) + (h.time.slice(0, 10) === ahead[0].time.slice(0, 10) ? "" : " tomorrow"), when = (h) => h === ahead[0] ? "this hour" : "around " + at(h), what = (code) => snowy(code) ? "Snow" : "Rain", like = (code) => weatherIcon(snowy(code) ? code : 61);
    if (!ahead.length) return null;
    const code = age >= OLD_H ? ahead[0].code : w.code; // an old reading does not know what falls now
    if (wet(code)) {
      const dry = ahead.slice(1).find((h) => h.rain < LIKELY && !wet(h.code));
      return [like(code), dry ? `${what(code)} should stop ${when(dry)}.` : `${what(code)} for the next ${span()}.`];
    }
    const likely = ahead.find((h) => h.rain >= LIKELY), maybe = ahead.find((h) => h.rain >= MAYBE || wet(h.code));
    if (likely) return [like(likely.code), `${what(likely.code)} likely ${when(likely)}.`];
    if (maybe) return [like(maybe.code), `${what(maybe.code)} possible ${when(maybe)}${maybe.rain ? `: ${maybe.rain}%` : ""}.`];
    return [ic("check"), `No rain in the next ${span()}.`];
  }
  function hours() {
    const strip = el("div", { class: "hours right", tabindex: "0", role: "group", "aria-label": `Next ${span()}`, "data-key": "hours" }, ...ahead.filter((_, i) => i % 2 === 0).map((h) =>
      el("div", { class: "hour" }, el("span", { class: "cap" }, hourOf(h)), weatherIcon(h.code, h.day, 20), el("span", { class: "sr" }, weatherName(h.code, h.day)), el("b", { class: "num" }, deg(h.temp)))));
    strip.addEventListener("scroll", () => { strip.classList.toggle("left", strip.scrollLeft > 2); strip.classList.toggle("right", strip.scrollLeft + strip.clientWidth < strip.scrollWidth - 2); }, { passive: true });
    strip.addEventListener("wheel", (e) => { if (e.deltaY) { e.preventDefault(); strip.scrollLeft += e.deltaY; } }, { passive: false });
    return el("div", { class: box(ctx) + " ahead" }, strip);
  }
  function days(list) {
    const low = Math.min(...list.map((d) => d.min));
    const range = Math.max(1, Math.max(...list.map((d) => d.max)) - low), part = (t) => (t - low) / range * 100, hide = { "aria-hidden": "true" };
    return el("div", { class: box(ctx) + " days", role: "list", "aria-label": "Next days" }, ...list.map((d) => {
      const bar = el("i"), chance = d.rain >= MAYBE ? d.rain + "%" : "";
      bar.style.left = part(d.min) + "%"; bar.style.right = 100 - part(d.max) + "%";
      return el("div", { class: "day-row num", role: "listitem" },
        el("span", { class: "sr" }, `${weekday(d.date, "long")}: ${weatherName(d.code)}, ${deg(d.min)} to ${deg(d.max)}${chance && `, rain ${chance}`}`),
        el("b", hide, weekday(d.date, "short")), weatherIcon(d.code, true, 18), el("span", { class: "cap", ...hide }, chance),
        el("span", { class: "quiet low", ...hide }, deg(d.min)), el("span", { class: "span", ...hide }, bar), el("span", { class: "high", ...hide }, deg(d.max)));
    }));
  }
  const head = () => el("div", { class: "place" }, el("div", { class: "words" }, el("h1", { class: "head cut" }, place.name), el("span", { class: "cut" }, place.region)),
    el("button", { class: "btn", "data-key": "place", onclick: () => pick(true) }, "Change Place"));
  function show() {
    const at = new Date(w.at * 1000), now = live ? Date.now() : +at, hour = hourAt(place.zone, now); // the sample stands still
    ahead = w.hours.filter((h) => h.time.slice(0, 13) >= hour).slice(0, 24); today = hour.slice(0, 10) || (w.hours[0]?.time ?? w.days[0]?.date ?? "").slice(0, 10);
    age = Math.floor((now - at) / 3600000);
    const next = w.days.filter((d) => d.date > today).slice(0, 6);
    const lines = [rain(), w.wind > WINDY && [windIcon(), `Strong wind, ${s.fahrenheit ? `${Math.round(w.wind * .6214)} mph` : `${Math.round(w.wind)} km/h`}.`], w.uv >= HIGH_UV && [ic("sun"), `The UV index is high: ${Math.round(w.uv)}.`]].filter(Boolean);
    body.replaceChildren(el("section", { class: "sky-now " + box(ctx) }, head(),
      el("div", { class: "degrees" }, el("span", { class: "num" }, deg(w.temp)), weatherIcon(w.code, w.day, 56)),
      el("p", { class: "sum" }, `${weatherName(w.code, w.day)}. Feels like ${deg(w.feels)}.`),
      ...(lines.length ? [el("ul", { class: "lines" }, ...lines.map(([icon, text]) => el("li", {}, icon, text)))] : []),
      el("p", { class: "cap source" }, `Open-Meteo, ${age >= 48 ? `${Math.floor(age / 24)} days ago` : age >= OLD_H ? `${age} h ago` : clock(at.getHours(), at.getMinutes())}`)),
      ...(ahead.length ? [hours()] : []), ...(next.length ? [days(next)] : []));
  }

  // ---------- picking a place ----------
  function pick(focus) {
    picking = true;
    let turn = 0, timer = 0, found = null;
    const field = el("input", { class: "field", id: "city", type: "text", autocomplete: "off", spellcheck: "false", maxlength: "80", "data-key": "city" });
    const list = el("div", { class: "rows found scroll" }), note = el("p", { class: "cap", role: "status" });
    const save = async (b, value) => { if (await act(b, "The place was not saved.", "set_settings", { patch: { weather_place: value } })) ctx.again(); };
    const clear = (text = "") => { list.replaceChildren(); note.textContent = text; };
    async function find() {
      clearTimeout(timer);
      const q = field.value.trim(), mine = ++turn;
      try {
        const all = await invoke("weather_find", { q });
        if (mine !== turn) return;
        hush("find"); found = q; clear(all.length ? "" : "No place with that name was found.");
        // data-key: that of the button which comes in its place, so that the focus has somewhere to go.
        list.append(...all.map((p) => el("button", { class: "row", "data-row": true, "data-key": "place", onclick: (e) => save(e.currentTarget, p) }, ic("place"), el("span", { class: "words" }, el("b", { class: "cut" }, p.name), el("span", { class: "cut" }, p.region)))));
      } catch (e) {
        if (mine !== turn) return;
        clear(); say(field, why(e, "Places could not be looked up. Check the internet connection."), "find");
      }
    }
    stopFinding = () => { clearTimeout(timer); ++turn; found = null; };
    field.addEventListener("input", () => { stopFinding(); if (field.value.trim().length >= LETTERS) timer = setTimeout(find, TYPING_MS); else { clear(); hush("find"); } });
    onKey = (e) => {
      const q = field.value.trim(), first = list.firstChild;
      if (e.key === "Escape" && place) { leave(); return true; }
      if (e.key === "ArrowUp" && first && document.activeElement === first) { field.focus(); return true; }
      if (document.activeElement !== field || e.isComposing) return false;
      if (e.key === "Enter" && found !== q) { if (q.length >= LETTERS) find(); return true; }
      if ((e.key === "Enter" || e.key === "ArrowDown") && first) { first.focus(); return true; }
      return false;
    };
    body.replaceChildren(el("section", { class: "pick " + box(ctx) },
      place ? el("div", { class: "top sub" }, el("button", { class: "round s", "aria-label": "Back to the weather", title: "Back to the weather", onclick: leave }, ic("back")), el("h1", { class: "head" }, "Change Place"))
        : el("div", { class: "hello" }, weatherIcon(2, true, 44), el("h1", { class: "title" }, "Which city?"), el("p", {}, "Its weather will be here and under Today.")),
      el("div", { class: "city" }, el("label", { class: "cap", for: "city" }, "City"), field, note, list),
      el("p", { class: "cap wx-about" }, "Only the place you type or choose is sent to Open-Meteo. Your location is not used."),
      ...(place ? [el("button", { class: "btn remove", "data-key": "city", onclick: (e) => save(e.currentTarget, null) }, `Remove ${place.name}`)] : [])));
    if (focus) field.focus();
  }
  function draw() {
    if (!place) pick(false);
    else if (w && w !== KEEP && samePlace(w.place, place)) show();
    else body.replaceChildren(el("section", { class: "sky-now " + box(ctx) }, head(), el("p", { class: "none" }, "There is no weather for this place yet. It appears as soon as Open-Meteo answers.")));
  }
  function leave() { stopFinding(); hush(); picking = false; onKey = () => false; draw(); body.querySelector('[data-key="place"]').focus(); }
  draw();

  return { node, ...clothes(ctx), keys: (e) => onKey(e), stop: () => stopFinding(), events: {
    "weather-changed": (v) => { if (picking) w = v; else ctx.again(); }, // Back shows it
    // While a city is typed only another place matters: a new build would take the words away.
    "settings-changed": (n) => { if (!samePlace(n.weather_place, place) || !picking && (n.fahrenheit !== s.fahrenheit || n.clock24 !== s.clock24)) ctx.again(); else s = n; },
  } };
}

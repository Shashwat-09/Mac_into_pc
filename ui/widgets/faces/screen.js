// How long this PC was used: today with its hours, the last seven days, the apps that were in front.
import { iconUrl } from "../../bridge.js";
import { el, sampleDay, setText, tiled } from "../kit.js";
import { sign } from "../signs.js";

const HOURS = 24, FEWEST = 8, DAYS = 7, FULL = 3600, APPS = { s: 0, m: 3, l: 5 };
/** Css px: how wide a chart of hours is, and what the label of an hour needs, "12 PM" and "12". */
const CHART = { s: 132, m: 132, l: 312 }, ROOM = [34, 18];
const sample = () => ({
  since: sampleDay(-21), now: 14,
  today: { seconds: 15120, hours: Array.from({ length: HOURS }, (_, h) => [1500, 3000, 2400, 3300, 600, 1800, 2520][h - 8] ?? 0), apps: [["Drawings", 5880], ["Browser", 4020], ["Mail", 2280], ["Notes", 1500], ["Player", 840]].map(([name, seconds]) => ({ name, target: "", seconds })) },
  week: [21300, 10500, 27600, 24300, 30000, 14100, 15120].map((seconds, i) => ({ date: sampleDay(i - 6), seconds })),
});

const num = (v) => Number.isFinite(v) && v > 0 ? v : 0, two = (n) => String(n).padStart(2, "0"), sum = (list) => list.reduce((a, b) => a + b, 0);
const dayOf = (d) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
/** Full minutes only: 59 seconds are none yet. */
const parts = (s) => { const m = Math.floor(s / 60); return [Math.floor(m / 60), m % 60]; };
const time = (s) => { const [h, m] = parts(s); return h ? `${h}h ${m}m` : `${m}m`; };
const said = (s) => { const [h, m] = parts(s), n = (v, word) => `${v} ${word}${v === 1 ? "" : "s"}`; return [...(h ? [n(h, "hour")] : []), ...(m || !h ? [n(m, "minute")] : [])].join(" "); };
const put = (n, k, v) => { if (n.getAttribute(k) !== v) n.setAttribute(k, v); };

/** The first and the last hour to show: those that were used, with free ones after them (late in the evening before them) up to eight. */
function span(hours, now) {
  let a = hours.findIndex((v) => v > 0), b = hours.findLastIndex((v) => v > 0); if (a < 0) a = b = now < 0 ? 8 : now;
  b = Math.min(HOURS - 1, Math.max(b, a + FEWEST - 1)); return [Math.min(a, b - FEWEST + 1), b];
}
/** The hours that get a line and a label: three, or else two, in the roundest steps that leave each label its room. */
function marks(a, b, wide, room) {
  const slot = wide / (b - a + 1), all = Array.from({ length: b - a + 1 }, (_, i) => a + i).filter((h) => (b + 1 - h) * slot >= room);
  for (const most of [3, 2]) for (const step of [6, 4, 3, 8, 12, 2]) { const at = all.filter((h) => h % step === 0); if (at.length === most && step * slot >= room) return at; }
  return all.slice(0, 1);
}

/** Bars stand under the lower edge of their box and are pushed up by a transform, so their round ends stay round. */
const lift = (bar, part) => { bar.style.transform = `translateY(${+(100 - Math.max(0, Math.min(1, part)) * 100).toFixed(2)}%)`; };

function hoursChart(size) {
  const bars = Array.from({ length: HOURS }, () => el("i", { class: "ws-bar" })), box = el("div", { class: "ws-bars" }, ...bars), dot = el("i", { class: "ws-dot" });
  const lines = [0, 1, 2].map(() => el("span", { class: "ws-line" })), node = el("div", { class: "ws-hours" }, ...lines, box, dot);
  return { node, set(hours, now, h24) {
    const [a, b] = span(hours, now), n = b - a + 1, at = marks(a, b, CHART[size], ROOM[+!!h24]), left = (h) => `${+((h - a) / n * 100).toFixed(3)}%`;
    box.style.setProperty("--n", n);
    bars.forEach((bar, h) => { bar.hidden = h < a || h > b; bar.classList.toggle("ws-now", h === now); lift(bar, hours[h] / FULL); });
    lines.forEach((line, i) => { const h = at[i]; line.hidden = h === undefined; if (line.hidden) return; line.style.left = left(h); setText(line, h24 ? two(h) : `${h % 12 || 12} ${h < 12 ? "AM" : "PM"}`); });
    dot.hidden = now < a || now > b; if (!dot.hidden) dot.style.left = left(now + .5);
  } };
}

function weekChart() {
  const days = Array.from({ length: DAYS }, () => { const bar = el("i", { class: "ws-bar" }), name = el("b"); return { bar, name, node: el("div", { class: "ws-day" }, el("div", { class: "ws-track" }, bar), name) }; });
  const mean = el("i", { class: "ws-mean" }), node = el("div", { class: "ws-week" }, ...days.map((d) => d.node), el("div", { class: "ws-over" }, mean));
  // The upper edge is a full hour, so that the other days stand still while today grows.
  return { node, set(week, average) {
    const top = Math.max(1, ...week.map((d) => Math.ceil(d.seconds / FULL))) * FULL;
    days.forEach((d, i) => { const w = week[i]; setText(d.name, w.date ? new Date(w.date + "T12:00").toLocaleDateString("en-US", { weekday: "narrow" }) : ""); d.node.classList.toggle("ws-none", !w.measured); lift(d.bar, w.seconds / top); });
    lift(mean, average / top);
  } };
}

/** White letters stay readable on each of them. */
const TILES = ["#0062c4", "#a8371c", "#6d45c9", "#1f7540", "#96500a", "#a62a66", "#4f5a6b"];
const first = (name) => (Intl.Segmenter ? [...new Intl.Segmenter().segment(name)][0]?.segment : [...name][0]) ?? "";
/** side: how wide the tile of an app is, in css px. */
function appRow(side) {
  const img = el("img", { alt: "", draggable: "false" }), letter = el("b"), tile = el("span", { class: "ws-icon" }, letter, img), name = el("span", { class: "ws-name", dir: "auto" }), used = el("span", { class: "ws-used" }), bar = el("i");
  let url = null; const show = (ok) => { img.hidden = !ok; letter.hidden = ok; };
  img.addEventListener("error", () => show(false));
  return { node: el("div", { class: "ws-app" }, tile, name, used, el("span", { class: "ws-share" }, bar)), set(a, whole) {
    setText(name, a.name); put(name, "title", a.name); setText(used, time(a.seconds)); bar.style.transform = `translateX(${+(Math.min(1, whole ? a.seconds / whole : 0) * 100 - 100).toFixed(2)}%)`;
    setText(letter, first(a.name).toUpperCase()); letter.style.background = TILES[[...a.name].reduce((n, c) => (n * 31 + c.codePointAt(0)) >>> 0, 5) % TILES.length];
    // The address changes with the icon style. One that failed is not asked for again each minute.
    const next = a.target ? iconUrl(a.target, tiled(img, side)) : ""; if (next === url) return; url = next; show(!!next); if (next) img.src = next; else img.removeAttribute("src");
  } };
}

/** The answer of the app with every gap filled. Null while nothing was measured. */
function read(d) {
  const today = num(d.today?.seconds), last = d.week?.at(-1)?.date ?? "", since = d.since || last;
  const week = Array.from({ length: DAYS }, (_, i) => { const w = d.week?.[(d.week?.length ?? 0) - DAYS + i], measured = !!w && (w.date >= since || i === DAYS - 1); return { date: w?.date ?? "", measured, seconds: measured ? num(w.seconds) : 0 }; });
  const known = week.filter((w) => w.measured); if (!today && !known.some((w) => w.seconds)) return null;
  const apps = (d.today?.apps ?? []).map((a) => ({ name: String(a.name ?? "").trim() || "Unknown App", target: a.target || "", seconds: num(a.seconds) })).filter((a) => a.seconds).sort((a, b) => b.seconds - a.seconds);
  return { today, date: last, fresh: since === last, week, average: known.length ? sum(known.map((w) => w.seconds)) / known.length : today, hours: Array.from({ length: HOURS }, (_, h) => num(d.today?.hours?.[h])), apps };
}

export const screen = {
  kind: "screen", name: "Screen Time", says: "How long you used the PC today, and which apps.", sizes: ["s", "m", "l"], needs: ["screen"],
  make(ctx) {
    const { size } = ctx, l = size === "l", total = el("b", { class: "ws-total" }), fresh = el("span", { class: "ws-fresh" }, "Measuring since today"), average = el("span", { class: "ws-average" });
    const hours = hoursChart(size), week = l ? weekChart() : null, rows = Array.from({ length: APPS[size] }, () => appRow(l ? 18 : 20)), none = el("p", { class: "ws-noapps" }, "No Apps Yet");
    const node = el("div", { class: "ws", role: "img" }, el("div", { class: "ws-head" }, el("span", { class: "ws-title" }, "Screen Time"), total, fresh, ...(l ? [average] : [])),
      ...(week ? [week.node] : []), hours.node, ...(rows.length ? [el("div", { class: "ws-apps" }, ...rows.map((r) => r.node), none)] : []),
      el("div", { class: "ws-empty" }, sign("screen", 28), el("b", {}, "No Time Yet"), el("span", {}, "It appears here after a minute of use.")));
    const own = ctx.preview ? sample() : null; let clock = null;
    function draw() {
      const d = own ?? ctx.data.screen, r = d && read(d); node.dataset.state = r ? "there" : d ? "none" : "wait";
      if (!r) { setText(total, "–"); put(node, "aria-label", d ? "Screen Time: No Time Yet. It appears here after a minute of use." : "Screen Time: No answer yet"); return; }
      // Right after midnight the last answer still speaks of the day before: then none of its hours is the present one.
      const now = own ? own.now : !r.date || r.date === dayOf(clock) ? clock.getHours() : -1;
      setText(total, time(r.today)); fresh.hidden = !r.fresh; hours.set(r.hours, now, ctx.data.settings?.clock24);
      if (week) { week.set(r.week, r.average); setText(average, `Average ${time(r.average)}`); }
      rows.forEach((row, i) => { const a = r.apps[i]; row.node.hidden = !a; if (a) row.set(a, r.today); }); none.hidden = r.apps.length > 0;
      const most = r.apps.slice(0, Math.max(3, APPS[size])).map((a) => `${a.name}, ${said(a.seconds)}`).join("; ");
      const busy = r.hours.indexOf(Math.max(...r.hours)), hour = new Date(2026, 0, 1, busy).toLocaleTimeString("en-US", { hour: "numeric", hour12: !ctx.data.settings?.clock24 });
      const before = l ? r.week.slice(0, -1).filter((w) => w.measured && w.date).map((w) => `${new Date(w.date + "T12:00").toLocaleDateString("en-US", { weekday: "long" })}, ${said(w.seconds)}`).join("; ") : "";
      put(node, "aria-label", `Screen Time today: ${said(r.today)}. ${r.hours[busy] ? `Most of it in the hour from ${hour}, ${said(r.hours[busy])}. ` : ""}${before ? `Days before: ${before}. ` : ""}${most ? `Most used: ${most}. ` : ""}Average ${said(r.average)} a day.${r.fresh ? " Measuring since today." : ""}`);
    }
    ctx.every("minute", (d) => { clock = d; draw(); }); ctx.on("screen", draw); ctx.on("settings", draw);
    return { node };
  },
};

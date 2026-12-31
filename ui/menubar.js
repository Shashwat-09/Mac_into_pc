// The menu bar: always there, 34 high. Only its items take the mouse; between them clicks go to what is below.
// The middle belongs to Atlas while it runs: nothing of ours stands there.
import { dress, emitMock, live, packUrl, relight, trayUrl, wallpaperUrl } from "./bridge.js";
import { contrast } from "./glass.js";
import { glyph, paint } from "./icons.js";
import { isFinder, isSettings, nameOf } from "./panel/menu.js";
import { el, ic, invoke, KEEP, listen, quiet, setText, why } from "./panel/parts.js";
import { weatherIcon, weatherName } from "./weather-icons.js";

const $ = (id) => document.getElementById(id);
const bar = $("bar"), html = document.documentElement;
const BAR = 34, TRAY_MAX = 4;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function retry(fn) { for (let wait = 1000; ; wait = Math.min(wait * 2, 30000)) { try { return await fn(); } catch { await sleep(wait); } } }

// Defaults until dress() gets through: the system theme, glass, 12 h clock, no window colour.
html.dataset.theme ??= matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
html.dataset.skin ??= "glass";
let settings = { clock24: false, clock_seconds: false, tray: true }, look = { bar_color: null, dark: html.dataset.theme === "dark" };
paint();
let ready = false; // everything below has run once: only then can it be laid out

// ---------- one sentence when something the user clicked did not work ----------
let noteTimer = 0, noteAct = "";
function say(text, act = "") {
  const note = $("note");
  clearTimeout(noteTimer);
  note.textContent = note.title = text; noteAct = act; note.hidden = false;
  $("left").classList.add("has-note");
  noteTimer = setTimeout(hush, 6000);
  layout();
}
function hush(act) {
  if ($("note").hidden || (act && act !== noteAct)) return;
  clearTimeout(noteTimer); $("note").hidden = true;
  $("left").classList.remove("has-note");
  layout();
}
$("note").addEventListener("click", () => hush());
listen("menu-failed", (text) => say(why(text, "That did not work."), "menu")); // the menu itself is closed by then

quiet("menu_word").then((text) => { if (text && text !== KEEP) say(text, "menu"); }); // said before this page was there

// ---------- colour: white or black ink, whichever can be read on more of what is behind the bar ----------
const WHITE = [255, 255, 255], INK = [21, 20, 26], BLACK = [0, 0, 0];
const mix = (a, b, k) => a.map((v, i) => v + (b[i] - v) * k);
const rgb = (c) => c.map(Math.round).join(" ");
const calm = ["(prefers-reduced-transparency: reduce)", "(prefers-contrast: more)"].map((q) => matchMedia(q));
const WIDE = 160;
let strip = null; // null: the wallpaper cannot be read

const share = (ink, grounds) => grounds.filter((g) => contrast(ink, g) < 4.5).length / grounds.length;
/** How badly it reads: 0 where all is well. White on white is worse than black on blue, which a glow can still help. */
const pain = (ink, grounds) => grounds.reduce((sum, g) => sum + Math.max(0, 4.5 / contrast(ink, g) - 1), 0) / grounds.length;
const lost = (ink, grounds) => grounds.filter((g) => contrast(ink, g) < 3).length > grounds.length * .1;
function onColour(bg) {
  const ink = contrast(WHITE, bg) >= contrast(INK, bg) ? WHITE : INK;
  return contrast(ink, bg) >= 4.5 ? ink : contrast(WHITE, bg) >= contrast(BLACK, bg) ? WHITE : BLACK; // mid tones: only the pure ones do
}
/** Each side has its own ink: a wallpaper is often dark at one end and light at the other. */
function tint() {
  const dark = settings.theme && settings.theme !== "auto" ? settings.theme === "dark" : look.dark;
  const solid = settings.skin === "solid" || calm.some((q) => q.matches);
  const bg = look.bar_color ?? (solid ? (dark ? [30, 30, 30] : [245, 245, 247]) : null);
  bar.style.backgroundColor = bg ? `rgb(${rgb(bg)})` : "";
  for (const side of [$("left"), $("right")]) html.dataset.theme = tintSide(side, bg); // as on glass: the tone follows what is behind
  relight();
}
/** The wallpaper behind it. rim: so much at both ends is empty. */
function behind(node, rim = 0) {
  const r = node.getBoundingClientRect(), from = Math.floor((r.left + rim) / innerWidth * WIDE), to = Math.ceil((r.right - rim) / innerWidth * WIDE);
  return strip?.filter((_, i) => i % WIDE >= from && i % WIDE < to) ?? [];
}
function tintSide(side, bg) {
  const under = behind(side), grounds = bg ? [bg] : under.length ? under : [[90, 90, 90]], all = [...side.querySelectorAll(":scope > .b:not(.battery), .battery > span, .menus > .b, .tray, :scope > .note")];
  let ink = bg ? onColour(bg) : share(WHITE, grounds) <= share(INK, grounds) + .1 ? WHITE : INK, turned = 0;
  // From the middle of the bar outwards, as many items as gain by it take the other ink. One change at the most, so that a side stays calm.
  const row = bg || !under.length ? [] : all.filter((n) => n.offsetWidth).map((n) => [n, behind(n, n.matches(".b") ? 6 : 0)]).filter(([, g]) => g.length);
  if (side.id === "left") row.reverse();
  const bad = row.map(([, g]) => new Map([WHITE, INK].map((c) => [c, pain(c, g)]))), not = (c) => (c === WHITE ? INK : WHITE);
  const cost = (outer, n) => bad.reduce((sum, b, i) => sum + b.get(i < n ? not(outer) : outer), 0);
  let least = cost(ink, 0);
  for (const outer of [WHITE, INK]) for (let n = 0; n < row.length; n++) { const c = cost(outer, n); if (c < least - .1) { least = c; ink = outer; turned = n; } }
  // An item right on the border of two colours cannot be right for both: it keeps the ink of its neighbours and gets more light (or shadow) behind it.
  const own = new Map(row.map(([n, g], i) => [n, g, i < turned ? not(ink) : ink]).filter(([, g, c], i) => i < turned || lost(c, g)).map(([n, ...rest]) => [n, rest]));
  for (const n of all) {
    n.classList.toggle("own", own.has(n));
    if (own.has(n)) { const [g, c] = own.get(n); wear(n, c, g); n.toggleAttribute("data-edge", lost(c, g)); } else for (const key of ["--ink", "--open"]) n.style.removeProperty(key);
  }
  return wear(side, ink, turned ? row.slice(turned).flatMap(([, g]) => g) : grounds, bg, !under.length);
}
/** Gives a side, or an item of it, its ink and what helps to read it. blind: nobody knows what is behind it. */
function wear(side, ink, grounds, bg = null, blind = false) {
  const bright = ink === WHITE;
  // The capsule is a touch of the ink itself. Where that would cost the text its contrast, it goes the other way.
  const own = bright ? .22 : .12, most = grounds.filter((g) => contrast(ink, mix(g, ink, own)) < 3).length > grounds.length / 5;
  side.style.setProperty("--open", most ? (bright ? "rgb(0 0 0 / .24)" : "rgb(255 255 255 / .4)") : `rgb(${rgb(ink)} / ${own})`);
  side.style.setProperty("--ink", `rgb(${rgb(ink)})`);
  const hard = share(ink, grounds) > .02 || blind;
  side.dataset.shade = bg ? "none" : bright ? (hard ? "strong" : "soft") : hard ? "light" : "none";
  return side.dataset.tone = bright ? "dark" : "light";
}

/** The strip of blurred wallpaper under the bar as a few hundred colours. Windows lays a picture down so that it fills the screen. */
let reading = 0;
async function readStrip() {
  const mine = ++reading;
  for (let tries = 0, wait = 2000; tries < 4; tries++, wait *= 2) {
    try {
      const answer = await fetch(wallpaperUrl());
      if (!answer.ok) throw new Error("no wallpaper");
      const img = await createImageBitmap(await answer.blob());
      const W = innerWidth, H = live ? screen.height : innerHeight, k = Math.max(W / img.width, H / img.height);
      const c = new OffscreenCanvas(WIDE, 4), x = c.getContext("2d", { willReadFrequently: true });
      x.imageSmoothingQuality = "high";
      x.drawImage(img, (img.width - W / k) / 2, (img.height - H / k) / 2, W / k, BAR / k, 0, 0, WIDE, 4);
      img.close();
      if (mine !== reading) return;
      const px = x.getImageData(0, 0, WIDE, 4).data;
      strip = Array.from({ length: px.length / 4 }, (_, i) => [px[i * 4], px[i * 4 + 1], px[i * 4 + 2]]);
      return tint();
    } catch { if (mine !== reading) return; }
    await sleep(wait);
    if (mine !== reading) return;
  }
  strip = null; tint(); // the next change of the look tries again
}
listen("look-changed", (l) => {
  const again = l.wallpaper !== look.wallpaper || (look.bar_color && !l.bar_color);
  look = l; tint();
  if (again) readStrip();
});
for (const q of calm) q.addEventListener("change", tint);
tint();

// ---------- clock ----------
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const FULL = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
const two = (n) => String(n).padStart(2, "0");
let timer = 0;
function tick() {
  clearTimeout(timer);
  const { clock24, clock_seconds } = settings, d = new Date(), h = d.getHours();
  const time = (sec) => clock24 ? `${two(h)}:${two(d.getMinutes())}${sec}` : `${h % 12 || 12}:${two(d.getMinutes())}${sec}\u202f${h < 12 ? "AM" : "PM"}`;
  const text = `${DAYS[d.getDay()]} ${MONTHS[d.getMonth()]} ${d.getDate()}  ${time(clock_seconds ? ":" + two(d.getSeconds()) : "")}`, wider = text.length !== $("clock").textContent.length;
  setText($("clock"), text);
  if (wider) layout();
  const said = `${FULL.format(d)}, ${time("")}`;
  if ($("clock").getAttribute("aria-label") !== said) $("clock").setAttribute("aria-label", said);
  const step = clock_seconds ? 1000 : 60000;
  timer = setTimeout(tick, step - (d.getTime() % step)); // aimed at the next boundary every time, so it cannot drift
}
tick();

// ---------- app in front ----------
let front = null;
function showFront(w) {
  front = w;
  setText($("app-name"), nameOf(w)); $("app").title = w?.title && w.title !== w.app_name ? w.title : "";
  $("menus").hidden = settings.app_menus === false;
  $("menus").querySelector('[data-view="go"]').hidden = !isFinder(w);
  $("menus").querySelector('[data-view="view"]').hidden = isSettings(w); // there is nothing to look at in another way
  layout();
}
const readFront = () => quiet("front").then((w) => { if (w !== KEEP) showFront(w); });
listen("front-changed", showFront);
listen("windows-changed", readFront); // a title can change without a change of window
readFront();

// ---------- status and numbers ----------
// The bar of the Mac shows none of these by itself: percent of the battery (`bar_percent`), weather (`bar_weather`), processor and
// memory (`bar_numbers`).
let status = null;
/** A full shape, bright as far as it is charged, with a bolt cut into it on the mains. */
let drawnCharge = "";
function showCharge(percent, charging) {
  const now = `${percent} ${charging}`;
  if (now === drawnCharge) return;
  drawnCharge = now;
  const part = (tag, props, ...kids) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
  const body = (more) => part("rect", { y: .5, width: 23, height: 12, rx: 3.9, ...more }), bolt = "M12.9 .6 7.6 7.2h3.300l-.9 5.200 5.400-6.700h-3.400Z";
  const holes = part("mask", { id: "bolt", maskUnits: "userSpaceOnUse", x: 0, y: 0, width: 26, height: 13 }, part("path", { d: "M0 0h26v13H0Z", fill: "#fff" }), ...(charging ? [part("path", { d: bolt, fill: "#000", stroke: "#000", "stroke-width": 2.2, "stroke-linejoin": "round" })] : []));
  const level = part("clipPath", { id: "level" }, part("rect", { width: Math.max(2.5, 23 * Math.min(100, percent) / 100), height: 13 }));
  $("charge").replaceChildren(part("svg", { viewBox: "0 0 26 13", width: 26, height: 13, fill: "currentColor" }, holes, level,
    part("g", { mask: "url(#bolt)" }, body({ opacity: .42 }), part("path", { d: "M24.2 4.5c1 .3 1.5 1 1.5 2s-.5 1.7-1.5 2Z", opacity: .5 }), body({ "clip-path": "url(#level)" })),
    ...(charging ? [part("path", { d: bolt })] : [])));
}
function showStatus(s) {
  status = s;
  const { wifi, battery: bat, hardware: hw, media } = s;
  // The same signs and words as in app/src/native/bar/words.rs: a cable comes first.
  $("wifi").hidden = !wifi?.available && !s.ethernet;
  if (!$("wifi").hidden) {
    const n = wifi?.signal ?? 100, idle = !s.ethernet && wifi.on && !wifi.ssid && wifi.signal == null;
    setText($("waves"), glyph(s.ethernet ? "ethernet" : !wifi.on ? "wifioff" : n < 25 ? "wifi1" : n < 50 ? "wifi2" : n < 75 ? "wifi3" : "wifi"));
    $("waves").style.opacity = idle ? .4 : "";
    tell("wifi", s.ethernet ? "Ethernet, connected" : !wifi.on ? "Wi-Fi off" : idle ? "Wi-Fi, not connected" : `Wi-Fi, ${wifi.ssid ?? "on"}`);
  }
  $("battery").hidden = !bat;
  if (bat) {
    showCharge(bat.percent, bat.charging);
    setText($("percent"), bat.percent + "%"); $("percent").hidden = !settings.bar_percent;
    tell("battery", `Battery ${bat.percent}%${bat.charging ? ", charging" : ""}`);
  }
  $("awake").hidden = !s.keep_awake;
  tell("control", s.keep_awake ? "Control Center, keep awake is on" : "Control Center");
  $("media").hidden = !media;
  if (media) tell("media", `${media.playing ? "Playing" : "Paused"}: ${[media.title, media.artist].filter(Boolean).join(", ") || media.app}`);
  $("numbers").hidden = !settings.bar_numbers || !hw;
  if (hw) {
    setText($("cpu"), hw.cpu + "%"); setText($("ram"), hw.mem_percent + "%");
    tell("numbers", `Processor ${hw.cpu}%, memory ${hw.mem_percent}%. Opens Task Manager`);
  }
  layout();
}
function tell(id, text) { const b = $(id); if (b.title !== text) { b.title = text; b.setAttribute("aria-label", text); } }
listen("status-changed", (s) => { showStatus(s); tick(); }); // the tick also corrects the clock after sleep
quiet("status").then((s) => { if (s !== KEEP && !status) showStatus(s); });

// ---------- weather ----------
let weather = null, told = false;
function showWeather() {
  const w = settings.bar_weather && settings.weather_place && weather;
  $("weather").hidden = !w;
  if (w) {
    const deg = Math.round(settings.fahrenheit ? w.temp * 9 / 5 + 32 : w.temp), name = weatherName(w.code, w.day);
    $("sky").replaceChildren(weatherIcon(w.code, w.day, 17));
    setText($("temp"), deg + (settings.fahrenheit ? "\u00b0F" : "\u00b0"));
    $("weather").title = `${name} in ${w.place?.name ?? settings.weather_place.name}`;
    $("weather").setAttribute("aria-label", `${$("weather").title}, ${deg} degrees${settings.fahrenheit ? " Fahrenheit" : ""}`);
  }
  layout();
}
listen("weather-changed", (w) => { told = true; weather = w; showWeather(); });
quiet("weather_now").then((w) => { if (w !== KEEP && !told) { weather = w; showWeather(); } });

// ---------- tray ----------
let tray = [], trayTold = false;
const icons = new Map(); // id -> { node, v }: nodes stay, so hover and focus survive a change
function trayButton(id) {
  const node = el("button", { class: "b" });
  const send = (button) => invoke("tray_click", { id, button }).then(() => hush("tray"), (e) => say(why(e, "The program did not respond."), "tray"));
  // The second click of a double click is the double click. A key press counts as one click.
  node.addEventListener("click", (e) => send(e.detail > 1 && e.detail % 2 === 0 ? "double" : "left"));
  node.addEventListener("contextmenu", () => send("right")); // also Shift+F10 and the menu key
  return { node, v: null };
}
function showTray() {
  const list = settings.tray === false ? [] : tray.slice(0, TRAY_MAX), box = $("tray");
  for (const [id, i] of icons) if (!list.some((t) => t.id === id)) { i.node.remove(); icons.delete(id); }
  list.forEach((t, at) => {
    if (!icons.has(t.id)) icons.set(t.id, trayButton(t.id));
    const i = icons.get(t.id), tip = t.tip || t.exe.split("\\").pop();
    i.node.title = tip; i.node.setAttribute("aria-label", tip.split("\n")[0]);
    if (i.v !== t.v) {
      i.v = t.v;
      const img = el("img", { src: trayUrl(t.id, t.v), alt: "", draggable: "false" });
      img.addEventListener("error", () => img.replaceWith(ic("apps")));
      i.node.replaceChildren(img);
    }
    if (box.children[at] !== i.node) box.insertBefore(i.node, box.children[at] ?? null);
  });
  box.hidden = !list.length;
  layout();
}
listen("tray-changed", (t) => { trayTold = true; tray = t ?? []; showTray(); });
quiet("tray_items").then((t) => { if (t !== KEEP && !trayTold) { tray = t; showTray(); } });

// ---------- settings ----------
function dressed(s) { settings = s; logo(); tint(); tick(); showFront(front); if (status) showStatus(status); showWeather(); showTray(); }
listen("settings-changed", dressed);
// The real theme and settings: try again after 1, 2, 4... up to 30 s while the bar runs on the defaults.
retry(dress).then((d) => { look = d.look(); dressed(d.settings()); readStrip(); });

/** The logo of the icon pack takes the ink of the bar when it is a plain shape; a picture with colours stays as it is. */
let logoUrl = "/__none";
async function logo() {
  const url = packUrl("logo", 64);
  if (url === logoUrl) return;
  logoUrl = url;
  let sign = el("img", { src: "logo.png", alt: "", draggable: "false" });
  try {
    const answer = await fetch(url);
    if (!answer.ok) throw new Error("no pack");
    const blob = await answer.blob(), img = await createImageBitmap(blob), x = new OffscreenCanvas(32, 32).getContext("2d");
    x.drawImage(img, 0, 0, 32, 32); img.close();
    const px = x.getImageData(0, 0, 32, 32).data, seen = [];
    for (let i = 0; i < px.length; i += 4) if (px[i + 3] > 200) seen.push([px[i], px[i + 1], px[i + 2]]);
    const plain = seen.length && seen.length < 900 && seen.every((c) => Math.max(...c) - Math.min(...c) < 24 && Math.abs(c[0] - seen[0][0]) < 60);
    if (plain) { sign = el("i", { class: "shape" }); sign.style.setProperty("--shape", `url("${url}")`); }
    else sign.src = url;
  } catch { /* our own sign */ }
  if (url === logoUrl) $("logo").replaceChildren(sign);
}

// ---------- buttons and what is open ----------
let open = null, opener = null, want = null, busy = false, slid = 0;
const views = [...document.querySelectorAll("[data-view]")], leftOnes = () => views.filter((b) => b.closest(".left") && b.offsetWidth);
function showOpen(view) {
  open = view ?? null;
  if (!open) want = null;
  // Several buttons open `control`: mark the one that was pressed, or Control Center when it came from elsewhere.
  const now = open && (opener?.dataset.view === open ? opener : open === "control" ? $("control") : views.find((b) => b.dataset.view === open));
  for (const b of views) b.setAttribute("aria-expanded", String(b === now));
}
listen("panel-view", (p) => showOpen(p?.view));
listen("search-open", (p) => $("search").setAttribute("aria-expanded", String(!!p?.view)));

// Widths of what hangs at the right, same as in windows_ui.rs.
const FREE = ["control", "today", "weather", "notes"], widthOf = (view) => ({ tray: 280, notes: 344 })[view] ?? { mac: 292, horizon: 360 }[settings.control_style] ?? 316;
function openPanel(b) {
  const r = b.getBoundingClientRect(), view = b.dataset.view;
  // On the left a menu begins 1 before the capsule of its title, on the right the right edges line up; what floats freely has its place 14 from the edge of the screen.
  const right = FREE.includes(view) ? innerWidth - 14 : r.right;
  const x = Math.max(0, Math.round(b.closest(".right") ? right - widthOf(view) : r.left - 4));
  const closing = open === view;
  opener = b;
  if (!live) emitMock("panel-view", { view: closing ? null : view }); // the app sends this event itself
  return invoke("open_panel", { view, x }).then(() => hush("panel"), (e) => say(why(e, "The menu could not open."), "panel"));
}
/** Another menu without a click. One opening at a time, and a pointer that hurries past opens only the last one. */
async function slide(b) {
  want = b;
  if (busy) return;
  busy = true;
  await sleep(30);
  while (want) {
    const next = want;
    want = null;
    if (!open || open === next.dataset.view) continue;
    slid = performance.now();
    await openPanel(next);
    if (open) showOpen(next.dataset.view); // the event may come later than the answer
  }
  busy = false;
}
/** The numbers lead to the Task Manager; with the right button to the Control Center, as before. */
const tasks = () => invoke("launch", { target: "taskmgr.exe" }).then(() => hush("panel"), (e) => say(why(e, "The task manager could not open."), "panel"));
$("numbers").addEventListener("contextmenu", () => openPanel($("numbers")));
for (const b of views) {
  if (b.id === "numbers") { b.addEventListener("click", tasks); continue; }
  // Pointer and button often arrive together: that click meant the menu the pointer has just opened.
  b.addEventListener("click", () => { if (!(b === opener && performance.now() - slid < 400) && want !== b) openPanel(b); });
  if (b.closest(".left")) b.addEventListener("pointerenter", (e) => { if (e.pointerType !== "touch" && open !== b.dataset.view && leftOnes().some((o) => o.dataset.view === open)) slide(b); else if (open === b.dataset.view) want = null; });
}
listen("menu-neighbour", (p) => {
  const all = leftOnes(), at = all.findIndex((b) => b.dataset.view === (want?.dataset.view ?? open));
  if (at >= 0) slide(all[(at + (p?.step < 0 ? -1 : 1) + all.length) % all.length]);
});
for (const id of ["logo", "app"]) $(id).addEventListener("contextmenu", () => openPanel($("logo")));
$("search").addEventListener("click", () => invoke("open_window", { name: "search" }).then(() => hush("search"), (e) => say(why(e, "Search could not open."), "search")));
document.addEventListener("contextmenu", (e) => e.preventDefault());

// ---------- Atlas in the middle ----------
let gap = null, gapTold = false;
listen("island-changed", (g) => { gapTold = true; gap = g; layout(); });
quiet("island").then((g) => { if (g !== KEEP && !gapTold) { gap = g; layout(); } });

// ---------- what fits, and where the bar takes the mouse ----------
const AIR = 8;
let inked = "";
/** What does not fit goes in the order of DESIGN.md: at the right from the left, at the left from the right. The app name is only cut. */
function layout() {
  if (!ready) return;
  const left = $("left"), right = $("right"), note = $("note"), away = (n) => () => n.classList.add("off");
  for (const n of bar.querySelectorAll(".off")) n.classList.remove("off");
  left.style.maxWidth = "";
  const all = settings.tray === false ? 0 : tray.length;
  $("more").hidden = all <= TRAY_MAX;
  const menus = [...$("menus").children].filter((b) => !b.hidden).reverse();
  // Without Atlas the menus go before the signs, as on the Mac.
  const free = (used) => innerWidth - used - 2 * AIR, least = $("logo").offsetWidth + 60;
  const roomR = gap ? innerWidth - (gap.x + gap.w + AIR) : free(Math.max(least, left.offsetWidth));
  const steps = [away($("media")), () => { if (all) { away($("tray"))(); $("more").hidden = false; } }, away($("weather")), away($("numbers")), away($("percent"))];
  for (const step of steps) { if (right.offsetWidth <= roomR) break; step(); }
  // The numbers are wide: without them there may be room for the weather again.
  if ($("weather").classList.contains("off")) { $("weather").classList.remove("off"); if (right.offsetWidth > roomR) away($("weather"))(); }
  const roomL = Math.max(0, gap ? gap.x - AIR : free(right.offsetWidth));
  if ($("note").hidden) for (const b of menus) { if (left.offsetWidth <= roomL) break; away(b)(); }
  left.style.maxWidth = roomL + "px";
  // A sentence is read whole: when two lines are not enough, the app name makes room as well.
  if (note.scrollHeight > note.clientHeight + 1 || note.scrollWidth > note.clientWidth + 1) away($("app"))();
  // Hardly any room at all: what one can also reach another way.
  for (const id of ["more", "battery", "wifi", "search", "control"]) { if (right.offsetWidth <= (gap ? roomR : free(least))) break; away($(id))(); }
  const ends = left.offsetWidth + " " + right.offsetWidth;
  if (ends !== inked) { inked = ends; tint(); } // other parts of the wallpaper lie under them now
  hot();
}
const rects = () => [...bar.querySelectorAll(".b, .note")].filter((b) => b.offsetWidth).map((b) => { const r = b.getBoundingClientRect(), x = Math.floor(r.left); return { x, y: 0, w: Math.ceil(r.right) - x, h: BAR }; });
// One loop at most: it runs until Windows knows the places of today, waiting 1, 2, 4... up to 30 s after a failure.
let sent = "", loops = 0, wake = null;
async function hot() {
  if (loops) return wake?.(); // the loop that runs picks up the new places
  loops++;
  for (let wait = 1000; ;) {
    const now = rects(), key = JSON.stringify(now);
    if (key === sent) break;
    try { await invoke("hot_rects", { rects: now }); sent = key; }
    catch { await new Promise((r) => { wake = r; setTimeout(r, wait); }); wake = null; wait = Math.min(wait * 2, 30000); } // without it the bar takes no clicks
  }
  loops--;
}
let was = innerWidth;
addEventListener("resize", () => { layout(); if (innerWidth !== was) { was = innerWidth; readStrip(); } }); // another screen size
document.fonts.ready.then(layout); document.fonts.addEventListener("loadingdone", layout); // other widths
ready = true; layout();

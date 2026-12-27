// The pieces of the Control Center in the mac style: what each is called, how large it is, where the gallery keeps it, what this PC must
// have for it, and how it is made. Their names stand in the setting `controls`: lower case letters and "_".
import { button, does, el, ic } from "../parts.js";
import { battery, glyph } from "../../icons.js";
import { draw, drawn } from "./signs.js";

/** Columns and rows of the grid. */
export const SIZES = { one: [1, 1], wide: [2, 1], big: [2, 2], long: [4, 1] };
/** Our order, while the person has none. */
export const FIRST = ["wifi", "now_playing", "bluetooth", "nearby", "mission", "mirror", "dark", "dock", "focus", "display", "sound"];
/** What the gallery shows first. */
export const SUGGESTED = ["saver", "lock", "awake", "screenshot", "today", "weather", "calculator", "mute", "nightlight", "activity"];
/** The kinds at the left of the gallery, with the colour of their square. */
export const KINDS = {
  battery: ["Battery", "bolt", "#1f9d45"], clock: ["Clock", "clock", "#1c1c1e"], connect: ["Connectivity", "wifi", "var(--blue)"], desk: ["Desktop & Dock", "dock", "#1c1c1e"],
  screen: ["Display & Brightness", "sun", "var(--blue)"], focus: ["Do Not Disturb", "focus", "var(--indigo)"], lock: ["Lock Screen", "lock", "#1c1c1e"], playing: ["Now Playing", "play", "var(--pink)"],
  shot: ["Screenshot", "camera", "#636366"], sounds: ["Sounds", "volume2", "var(--red)"], tools: ["Utilities", "calc", "#636366"], weather: ["Weather", "cloud", "#2f7fd1"],
};
export const sign = (name, size) => drawn(name) ? draw(name, size) : ic(name);
const page = (what) => does("Windows settings could not open.", "launch", { target: "ms-settings:" + what });

const tap = (icon, label, run) => el("button", { class: "face", "aria-label": label, title: label, ...(run && { onclick: run }) }, sign(icon));
const words = (b, sub) => [el("b", { class: sub ? "cut" : "two-lines" }, b), ...(sub ? [" ", sub] : [])];
/** A capsule that is one button: disc, name and a second line. */
const way = (disc, run, ...lines) => el("button", { class: "face way", ...(run && { onclick: run }) }, el("span", { class: "round" }, disc), el("span", { class: "words" }, ...lines));
/** The disc switches, the words open the sheet with more. */
const net = (name, label) => (d) => el("div", { class: "face way" }, d.flip(name, el("button", { class: "round", "aria-label": label, title: label }, ic(name))),
  el("button", { class: "words", title: `${label}\u2026`, "aria-haspopup": "dialog", onclick: () => d.open(name) }, ...words(label, d.state(name))));
/** A large square that is one button: the sign above, the name below. */
const card = (icon, label, run) => el("button", { class: "face card", onclick: run }, sign(icon, 30), el("b", { class: "two-lines" }, label));
const flip = (name, icon, label) => (d) => d.flip(name, tap(icon, label));
const leads = (icon, label, target) => () => tap(icon, label, page(target));

export const PIECES = {
  wifi: { name: "Wi-Fi", size: "wide", kind: "connect", icon: "wifi", more: "network internet wireless", make: net("wifi", "Wi-Fi") },
  bluetooth: { name: "Bluetooth", size: "wide", kind: "connect", icon: "bluetooth", more: "headphones mouse", make: net("bluetooth", "Bluetooth") },
  now_playing: { name: "Now Playing", size: "big", kind: "playing", icon: "music", more: "music media play pause song", make(d) {
    const m = d.media();
    return el("section", { class: "face playing", "aria-label": "Now Playing" }, m.cover, el("div", { class: "words" }, m.song, m.artist), el("div", { class: "keys" }, m.prev, m.play, m.next));
  } },
  nearby: { name: "Nearby Sharing", size: "wide", kind: "connect", icon: "nearby", label: ["Nearby", "Sharing"], more: "send receive files airdrop", make: () => way(sign("nearby", 24), page("crossdevice"), ...words("Nearby", el("span", { class: "cut" }, "Sharing"))) },
  hotspot: { name: "Mobile Hotspot", size: "one", kind: "connect", icon: "hotspot", more: "share internet", make: leads("hotspot", "Mobile Hotspot", "network-mobilehotspot") },
  airplane: { name: "Airplane Mode", size: "one", kind: "connect", icon: "airplane", more: "flight", make: leads("airplane", "Airplane Mode", "network-airplanemode") },
  vpn: { name: "VPN", size: "one", kind: "connect", icon: "shield", more: "private network tunnel", make: leads("shield", "VPN", "network-vpn") },

  mission: { name: "Mission Control", size: "one", kind: "desk", icon: "mission", more: "windows overview desktops", make: () => tap("mission", "Mission Control", does("Mission Control could not open.", "mission_open")) },
  dock: { name: "Hide Dock", size: "one", kind: "desk", icon: "dock", more: "show dock", make: flip("dock", "dock", "Hide Dock") },
  desktop: { name: "Show Desktop", size: "one", kind: "desk", icon: "desktop", more: "windows aside", make: () => tap("desktop", "Show Desktop", does("The windows did not step aside.", "show_desktop")) },
  launchpad: { name: "Applications", size: "one", kind: "desk", icon: "apps", more: "apps launchpad programs", make: () => tap("apps", "Applications", does("The apps could not open.", "open_window", { name: "launchpad" })) },
  search: { name: "Spotlight", size: "one", kind: "desk", icon: "search", more: "search find", make: () => tap("search", "Spotlight", does("Search could not open.", "open_window", { name: "search" })) },
  tray: { name: "Tray Icons", size: "one", kind: "desk", icon: "tray", more: "taskbar background apps", make: (d) => tap("tray", "Tray Icons", () => d.go("tray")) },

  display: { name: "Display", size: "long", kind: "screen", icon: "sun", needs: "brightness", more: "brightness screen", make: (d) => long(d, "display", "Display", "brightness") },
  dark: { name: "Dark Mode", size: "one", kind: "screen", icon: "darkmode", more: "light appearance", make: flip("dark", "darkmode", "Dark Mode") },
  nightlight: { name: "Night Light", size: "one", kind: "screen", icon: "nightlight", more: "warm blue night shift", make: leads("nightlight", "Night Light", "nightlight") },
  mirror: { name: "Screen Mirroring", size: "one", kind: "screen", icon: "mirror", more: "cast wireless display tv", make: () => tap("mirror", "Screen Mirroring", does("Windows could not look for screens.", "launch", { target: "ms-settings-connectabledevices:devicediscovery" })) },
  projector: { name: "Second Screen", size: "one", kind: "screen", icon: "display", more: "projector project extend duplicate monitor", make: () => tap("display", "Second Screen", does("The choice of screens could not open.", "launch", { target: "DisplaySwitch.exe" })) },
  text_size: { name: "Text Size", size: "one", kind: "screen", icon: "text", more: "bigger letters accessibility", make: leads("text", "Text Size", "easeofaccess-display") },

  // Its name in the settings is still "focus": what was kept before goes on working.
  focus: { name: "Do Not Disturb", size: "wide", kind: "focus", icon: "focus", more: "dnd focus quiet moon silence notifications", make: (d) => d.dnd(way(ic("focus"), null, el("b", { class: "two-lines" }, "Do Not Disturb"), " ", d.state("dnd"))) },
  notifications: { name: "Notifications", size: "one", kind: "focus", icon: "bell", more: "notification center messages", make: (d) => tap("bell", "Notifications", d.notes) },

  lock: { name: "Lock Screen", size: "one", kind: "lock", icon: "lock", more: "sign in", make: (d) => tap("lock", "Lock Screen", d.lock) },
  saver: { name: "Start Screen Saver", size: "big", kind: "lock", icon: "saver", more: "start clock", make: () => card("saver", "Start Screen Saver", does("The screen saver did not start.", "saver_begin")) },
  awake: { name: "Keep Awake", size: "one", kind: "lock", icon: "cup", more: "caffeine sleep", make: flip("awake", "cup", "Keep Awake") },

  screenshot: { name: "Screenshot", size: "wide", kind: "shot", icon: "camera", more: "capture picture of the screen", make: (d) => way(ic("camera"), d.shot, ...words("Screenshot")) },

  sound: { name: "Sound", size: "long", kind: "sounds", icon: "volume", needs: "volume", more: "volume loud output speakers", make: (d) => long(d, "sound", "Sound", "volume", button("speaker", "Sound Output", d.sound, { class: "round out" })) },
  mute: { name: "Mute", size: "one", kind: "sounds", icon: "mute", more: "silent volume", make: flip("muted", "mute", "Mute") },
  app_volumes: { name: "App Volumes", size: "one", kind: "sounds", icon: "mixer", more: "mixer sound per app", make: (d) => tap("mixer", "App Volumes", d.sound) },

  battery: { name: "Battery", size: "wide", kind: "battery", icon: "bolt", needs: "battery", more: "power charge", make(d) {
    const s = ic("bolt"), n = el("b", { class: "num" }), node = el("button", { class: "face charge", onclick: page("powersleep") }, s, n);
    d.gauge("battery", (v, more, b) => { s.textContent = glyph(battery(v, b?.charging)); n.textContent = v + "%"; node.title = more; node.setAttribute("aria-label", `Battery ${v}%${more && ", " + more}`); });
    return node;
  } },
  activity: { name: "Activity", size: "wide", kind: "tools", icon: "tasks", more: "processor memory cpu task manager", make(d) {
    const cpu = el("b", { class: "cut num" }), mem = el("span", { class: "cut num" });
    d.gauge("cpu", (v) => { cpu.textContent = `CPU ${v}%`; }); d.gauge("memory", (v, more) => { mem.textContent = `Memory ${v}%`; mem.title = more; });
    return way(ic("tasks"), does("The task manager could not open.", "launch", { target: "taskmgr.exe" }), cpu, mem);
  } },

  clock: { name: "Clock", size: "one", kind: "clock", icon: "clock", more: "alarm timer stopwatch", make: () => tap("clock", "Clock and Alarms", does("The clock could not open.", "launch", { target: "ms-clock:" })) },
  today: { name: "Today", size: "wide", kind: "clock", icon: "calendar", more: "calendar date month", make: (d) => way(ic("calendar"), () => d.go("today"), ...words("Today", el("span", { class: "cut" }, new Date().toLocaleDateString("en-US", { month: "short", day: "numeric" })))) },
  weather: { name: "Weather", size: "wide", kind: "weather", icon: "cloud", more: "forecast rain temperature", make(d) { const w = d.sky(); return way(w.icon, () => d.go("weather"), w.temp, w.name); } },
  calculator: { name: "Calculator", size: "one", kind: "tools", icon: "calc", more: "math", make: () => tap("calc", "Calculator", does("The calculator could not open.", "launch", { target: "calc.exe" })) },
  settings: { name: "System Settings", size: "one", kind: "tools", icon: "settings", more: "mac_into_pc preferences options", make: (d) => tap("settings", "System Settings", d.settings) },
};
/** A name, a slider and perhaps a round button. The name opens the sheet with more. */
function long(d, what, label, bar, more) {
  const node = el("div", { class: "face long" + (more ? " out" : "") }, el("h2", {}, el("button", { title: `${label}\u2026`, "aria-haspopup": "dialog", onclick: () => d.open(what) }, label)), d.slide(bar));
  if (more) node.append(more);
  return node;
}

/** The names of the setting that we know, each once; ours when there is none. */
export function chosen(names) {
  const all = [...new Set(Array.isArray(names) ? names : [])].filter((n) => Object.hasOwn(PIECES, n));
  return all.length ? all : [...FIRST];
}
/** What the setting keeps: nothing for our own order, so that a later one of ours can still come. */
export const kept = (names) => names.join() === FIRST.join() ? [] : names;

/** Where each piece stands: the first place from the top left that is free and large enough. `more`: so many free rows below. */
export function place(names, more = 0) {
  const taken = new Set(), spots = new Map(), free = []; let rows = 0;
  for (const n of names) {
    const [w, h] = SIZES[PIECES[n].size];
    for (let at = 0; at < 4 * 4 * names.length; at++) { // no piece is higher than two rows: there is always room before that
      const x = at % 4, y = Math.floor(at / 4), cells = Array.from({ length: w * h }, (_, i) => (y + Math.floor(i / w)) * 4 + x + i % w);
      if (x + w > 4 || cells.some((c) => taken.has(c))) continue;
      cells.forEach((c) => taken.add(c)); spots.set(n, { x, y, w, h }); rows = Math.max(rows, y + h);
      break;
    }
  }
  if (more) for (let c = 0; c < (rows + more) * 4; c++) if (!taken.has(c)) free.push({ x: c % 4, y: Math.floor(c / 4) });
  return { spots, free, rows };
}

// The pages of the settings window, in the order and with the names of System Settings on the Mac.
import { call, filmUrl, iconUrl, live, on, packUrl, sharp, wallUrl } from "../bridge.js";
import { solve } from "../glass.js";
import { el, ic, setText, why } from "../panel/parts.js";
import { addPhoto, centers, chip, desk, fillSeats, islandView, launcher, pieces, SCENES, sheets, sign, tile, views } from "./art.js";
import { build, busy, deed, deedRow, draw, drawn, fail, flip, group, head, hide, hush, isHeld, kept, now, picks, pop, popButton, radios, range, row, save, say, showRest, slide, trickle, trickleKey, wide } from "./controls.js";

const root = document.documentElement;
const words = (text) => el("p", { class: "lead" }, text);
/** What a page asks for when it is looked at. */
export const news = {};
/** settings.js puts its own in: to another page. */
export const way = { go() {}, close() {} };

/** More words by which the search finds a page. */
export const more = {};

// ---------- rows that lead somewhere ----------
/** to: the name of a page, or an address of the Windows settings. */
function lead(name, icon, colour, to, also) {
  const away = to.startsWith("ms-settings:"), at = el("p", { class: "oops", role: "alert" });
  const b = el("button", { class: "line" }, chip(icon, colour, "m"), el("span", { class: "say" }, name), sign(away ? "open" : "right"));
  if (away) b.append(el("span", { class: "sr" }, "Opens the Windows settings"));
  b.addEventListener("click", async () => {
    if (!away) return way.go(to);
    hush();
    try { await call("launch", { target: to }); } catch (e) { fail(at, e, "The Windows settings did not open."); }
  });
  const node = el("div", { class: "set leads" }, b, at);
  if (away) build.known.push({ page: build.page, name, words: `${name} ${also ?? ""} windows`.toLowerCase(), node });
  else more[to] = also ?? "";
  return { node };
}
/** The card at the top of a page: its sign, its name and what it is for. */
const card = (face, name, text) => el("div", { class: "wgroup card" }, face, el("p", { class: "name" }, name), el("p", { class: "about" }, text));

// ---------- the user ----------
const mine = { name: "", picture: null, version: "" };
const faces = [], names = [], versions = [];
/** A round picture, or a grey one with the first letter. */
export function face(cls = "") {
  const n = el("span", { class: "face " + cls, "aria-hidden": "true" });
  faces.push(() => {
    const letter = [...mine.name.trim()][0]?.toUpperCase();
    n.replaceChildren(mine.picture ? el("img", { src: mine.picture, alt: "", draggable: "false", onerror: () => n.replaceChildren(letter ?? ic("person")) }) : letter ?? ic("person"));
  });
  return n;
}
export const nameTag = (cls) => { const n = el("span", { class: cls }); names.push(() => { setText(n, mine.name || "Your Account"); n.title = mine.name; }); return n; };
export async function readAccount() {
  try { Object.assign(mine, await call("account")); } catch { /* the row stays with its sign */ }
  for (const f of [...faces, ...names, ...versions]) f();
}
const version = (node, text) => { versions.push(() => { node.hidden = !mine.version; setText(node, text(mine.version)); }); node.hidden = true; return node; };

const account = () => [el("div", { class: "whois" }, face("l"), nameTag("name"), el("p", {}, "Windows Account")),
  group(lead("Personal Information", "person", "var(--grey)", "ms-settings:yourinfo", "name picture photo"), lead("Sign-In & Security", "lock", "var(--grey)", "ms-settings:signinoptions", "password pin fingerprint")),
  words("Your name and your picture come from Windows and are changed there.")];

// ---------- general ----------
function general() {
  const quit = deed("Quit Mac_into_pc", () => call("quit"), "Mac_into_pc could not quit, so it is still running.");
  return [card(chip("settings", "var(--grey)", "l"), "General", "Manage the overall setup of Mac_into_pc, such as its version, the clock and what opens when you sign in."),
    group(lead("About", "laptop", "var(--grey)", "About", "version logo"), lead("Software Update", "update", "var(--grey)", "Software Update", "version new"), lead("Storage", "disk", "var(--grey)", "ms-settings:storagesense", "disk space full")),
    group(lead("Login Items", "login", "var(--grey)", "Login Items", "autostart start with windows"), lead("Date & Time", "date", "var(--blue)", "Date & Time", "clock"), lead("Language & Region", "globe", "var(--blue)", "ms-settings:regionlanguage", "keyboard layout")),
    group(lead("Windows Settings", "windows", "var(--blue)", "ms-settings:", "wi-fi wlan bluetooth network display printer")),
    group(deedRow("Quit", "The menu bar and the Dock close, and the Windows taskbar comes back.", quit, { also: "mac_into_pc exit stop close" }))];
}
/** The logo of the icon pack, else ours. */
const logos = [];
export const marks = () => { for (const f of logos) f(); };
/** wide: how wide it is drawn, in css px. */
export function logo(cls, wide) {
  const i = el("img", { class: cls, src: "logo.png", alt: "", draggable: "false" });
  logos.push(() => { const n = new Image(); n.onload = () => { i.src = n.src; }; n.onerror = () => { i.src = "logo.png"; }; n.src = packUrl("logo", sharp(wide)); });
  return i;
}
const value = (more = {}) => el("span", { class: "value", ...more });
function about() {
  const memory = value(), mem = row("Memory", "", memory), own = value(), title = el("p", { class: "name" }, "Mac_into_pc");
  /** Away only when Windows says nothing about it: the search has to find the row before the page was open. */
  news.about = async () => {
    try { const gb = (await call("status")).hardware?.mem_total_gb; hide([mem.node], !gb, title); if (gb) setText(memory, `${Math.round(gb)} GB`); }
    catch { setText(memory, memory.textContent || "Not Known"); }
  };
  const pc = deed("About This PC\u2026", () => call("small_open", { what: "about", arg: null }), "This window did not open.");
  return [el("div", { class: "whois" }, logo("logo", 76), title, el("p", {}, "A desktop for Windows, made for you.")),
    group(row("Version", "", version(own, (v) => v)), deedRow("This PC", "", pc, { also: "chip processor" }), mem),
    group(lead("More About This PC", "laptop", "var(--grey)", "ms-settings:about", "windows edition device name"))];
}
const update = () => [el("div", { class: "wgroup self" }, logo("", 40), el("div", {}, el("b", {}, "Mac_into_pc"), version(el("p", {}), (v) => `Version ${v}`))),
  words("Mac_into_pc does not look for new versions by itself. You get a new one as a file, and your settings stay."),
  head("Windows"), group(lead("Windows Update", "update", "var(--blue)", "ms-settings:windowsupdate"))];
const login = () => [head("Open at Login"), words("This opens by itself when you sign in to Windows."), group(flip("autostart", "Mac_into_pc", "Menu bar, Dock and all that belongs to them.", { also: "autostart start with windows open at login startup" })),
  group(lead("Other Programs", "apps", "var(--grey)", "ms-settings:startupapps", "autostart startup"))];
const clock = () => group(flip("clock24", "24-hour time", "17:30 in place of 5:30 PM.", { also: "clock hours am pm" }), flip("clock_seconds", "Show seconds", "", { also: "clock time" }));
const date = () => [clock(), group(lead("Set Date and Time", "clock", "var(--grey)", "ms-settings:dateandtime", "time zone"))];

// ---------- accessibility ----------
const access = () => [card(chip("access", "var(--blue)", "l"), "Accessibility", "Make Mac_into_pc easier to see. The size of text, contrast and moving effects follow your choice in Windows."),
  head("Display"), group(flip("skin", "Reduce transparency", "Menus, panels, windows and the Dock become solid.", { shown: (v) => v === "solid", value: (on) => on ? "solid" : "glass", also: "glass skin solid opaque blur" }),
    flip("cursor", "Mac pointers", "In place of the plain ones of Windows. A pointer set you chose yourself stays.", { also: "mouse cursor arrow" })),
  group(lead("Windows Accessibility", "access", "var(--blue)", "ms-settings:easeofaccess", "text size contrast animation magnifier narrator"))];

// ---------- appearance ----------
const TONES = { "#3478f6": "Blue", "#a550a7": "Purple", "#f74f9e": "Pink", "#ff5257": "Red", "#f7821b": "Orange", "#ffc600": "Yellow", "#62ba46": "Green", "#8c8c8c": "Graphite" };
const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
let paper = null;
export const light = (l) => paper?.style.setProperty("--c", `rgb(${l.accent.join(" ")})`);

/** A bit of a window over the wallpaper. Its glass is worked out like that of the menus: by what lies behind it and by the slider. */
function glassView() {
  const sheetOf = (cls, ...kids) => el("span", { class: "pane " + cls }, ...kids);
  const panes = [sheetOf("two", ic("share"), ic("more")), sheetOf("one", ic("copy")), sheetOf("wide", ic("search"), el("span", {}, "Search"))];
  const view = el("div", { class: "glassview", "aria-hidden": "true" }, el("div", { class: "scene" }), ...panes, el("b", {}, "Behind the glass"));
  let small = null;   // the wallpaper as it lies behind the panes, a quarter of its size
  const W = 268, H = 145, Q = 4;
  const put = () => {
    const theme = root.dataset.theme, c = small?.getContext("2d");
    for (const p of panes) {
      const seen = [];
      if (c && p.offsetWidth) {
        const d = c.getImageData(p.offsetLeft / Q | 0, p.offsetTop / Q | 0, Math.max(1, p.offsetWidth / Q | 0), Math.max(1, p.offsetHeight / Q | 0)).data;
        for (let i = 0; i < d.length; i += 4) seen.push([d[i], d[i + 1], d[i + 2]]);
      }
      const s = solve(seen, theme === "dark" ? "dark" : "light", root.dataset.skin === "solid" ? "solid" : "glass", theme === "dark");
      p.style.setProperty("--pane-tint", `rgb(${s.tint.map(Math.round).join(" ")} / ${s.alpha.toFixed(3)})`);
    }
  };
  news.glass = async () => {
    try {
      const img = await createImageBitmap(await (await fetch(wallUrl(live ? Date.now() : 0))).blob());
      const k = Math.max(W / img.width, H / img.height), w = img.width * k / Q, h = img.height * k / Q;
      small = new OffscreenCanvas(W / Q | 0, H / Q | 0);
      const c = small.getContext("2d", { willReadFrequently: true });
      c.filter = "blur(2px)"; c.drawImage(img, (W / Q - w) / 2, (H / Q - h) / 2, w, h);
      img.close();
    } catch { small = null; }
    put();
  };
  for (const key of ["glass_amount", "skin", "theme"]) drawn(key, () => { if (kept.all) requestAnimationFrame(put); });
  return { view, put };
}

function appearance() {
  const g = glassView();
  const bar = slide("glass_amount", "Liquid Glass", 0, 100, (v) => v < 34 ? `Clear, ${v} percent` : v > 66 ? `Tinted, ${v} percent` : `${v} percent`);
  const glass = row("Liquid Glass", "", el("div", { class: "glassbox" }, g.view, el("div", { class: "size" }, sheets(false), bar.node, sheets(true))), { key: "glass_amount", also: "clear tinted transparent transparency blur" });
  bar.at = glass.at;
  glass.node.classList.add("high");
  // The look of the page itself follows while the hand is on the slider.
  drawn("glass_amount", (v) => { root.dataset.amount = v; g.put(); });
  drawn("skin", (v) => { const off = v === "solid"; bar.input.disabled = off; bar.node.classList.toggle("off", off); });

  const input = el("input", { type: "color", "aria-label": "Your own color" }), own = el("label", { class: "tone own", title: "Your own color" }, input);
  const tone = (v, name) => { const b = el("button", { class: "tone", "data-value": v, "aria-label": name, title: name }); if (v !== "wallpaper") b.style.setProperty("--c", v); return b; };
  paper = tone("wallpaper", "From the wallpaper");
  const tones = [...Object.entries(TONES).map(([v, name]) => tone(v, name)), paper], tag = el("span", { class: "tag" });
  let color;
  const set = radios("accent", "tones", tones, () => color.at);
  color = row("Color", "", el("div", { class: "colors" }, own, set, tag), { key: "accent", also: "accent colour blue purple pink red orange yellow green graphite wallpaper" });
  color.node.classList.add("high");
  set.setAttribute("aria-labelledby", color.id);
  drawn("accent", (v) => {
    const owned = v !== "wallpaper" && !(v in TONES), here = owned ? own : tones.find((b) => b.dataset.value === v);
    own.classList.toggle("on", owned);
    input.setAttribute("aria-label", owned ? "Your own color, in use" : "Your own color");
    if (owned) { input.value = v; own.style.setProperty("--c", v); }
    setText(tag, owned ? "Your Own" : TONES[v] ?? "Wallpaper");
    tag.style.setProperty("--n", here === own ? 0 : tones.indexOf(here) + 1);
  });
  trickleKey(input, "accent", () => input.value, () => color.at);

  const last = (path) => path.split(/[\\/!]/).filter(Boolean).pop() ?? path;
  const pack = pop("icon_pack", "Icon pack", "", [["auto", "Automatic"], ["", "None"]], { other: last, also: "mac icons theme" });
  news.packs = async () => {
    try { pack.items([["auto", "Automatic"], ["", "None"], ...(await call("icon_packs")).map((p) => [p.path, p.name])]); say(pack.at, ""); }
    catch (e) { say(pack.at, why(e, "Mac_into_pc could not look for icon packs.")); }
  };
  const style = picks("icon_style", "Icon style", "", ["default", "dark", "clear", "tinted"].map((v) => [v, v[0].toUpperCase() + v.slice(1), tile(v)]), { under: false, cls: "small" });
  style.node.classList.add("airy");
  const change = deed("Change Icons\u2026", async () => way.go("Icons"), "");
  return [group(picks("theme", "Appearance", "", [["light", "Light", desk(false)], ["dark", "Dark", desk(true)], ["auto", "Auto", desk(false), desk(true)]], { under: false, also: "theme mode night" }), glass),
    head("Theme"), group(color), group(style, pack, deedRow("Icons of single apps", "", change, { also: "tiles picture change icon" })),
    head("Windows"), group(flip("window_glass", "All-glass windows", "The desktop shines through the whole Finder and these settings, not only through their side.", { also: "liquid glass transparent finder" }))];
}

/** The icon of an app, for a row. */
const image = (target) => { const i = el("img", { src: iconUrl(target, sharp(30)), alt: "", draggable: "false" }); i.style.width = i.style.height = sharp(30) / devicePixelRatio + "px"; i.onerror = () => { i.style.visibility = "hidden"; }; return i; };
function icons() {
  const last = (path) => path.split(/[\\/!]/).filter(Boolean).pop() ?? path;
  let apps = [], drawnAs = "";
  const box = popButton(() => portrait()), picture = el("span", { class: "app" }, box), which = row("App", "", picture);
  box.id = which.id + "c"; box.setAttribute("aria-labelledby", `${which.id} ${which.id}c`);
  const field = el("input", { class: "field path", type: "text", placeholder: "C:\\Pictures\\icon.png", "aria-label": "Path of a picture", autocomplete: "off", spellcheck: "false", maxlength: "400" });
  const use = el("button", { class: "btn" }, "Use This Picture"), path = row("Picture", "", field);
  path.node.firstChild.append(use);
  const chosen = () => apps[box.at()];
  const ready = () => { const off = !chosen() || !field.value.trim(); if (off && use === document.activeElement) field.focus(); use.disabled = off; };
  const portrait = () => { picture.querySelector("img")?.remove(); if (chosen()) picture.prepend(image(chosen().target)); ready(); };
  news.apps = async () => {
    try {
      const was = chosen()?.target, seen = new Set();
      apps = (await call("dock_items")).filter((i) => i.kind === "app" && i.target && !seen.has(i.target) && seen.add(i.target));
      box.items(apps.map((a) => a.name));
      box.put(apps.length ? Math.max(0, apps.findIndex((a) => a.target === was)) : -1);
      box.disabled = !apps.length;
      say(which.at, apps.length ? "" : "There is no app in the Dock and none is running.");
      list();
    } catch (e) { say(which.at, why(e, "The apps in the Dock could not be read.")); }
    portrait();
  };
  field.addEventListener("input", ready);
  field.addEventListener("keydown", (e) => { if (e.key === "Enter" && !use.disabled) use.click(); });
  /** True when the picture was taken or given back. Then the settings are read again: they hold the list. */
  const change = async (target, file, at, bad) => {
    hush();
    try { await call("icon_set", { target, path: file }); } catch (e) { fail(at, e, bad); return false; }
    try { kept.all = await call("get_settings"); showRest(); } catch { /* the event brings them */ }
    return true;
  };
  use.addEventListener("click", () => busy(use, async () => {
    const file = field.value.trim().replace(/^"(.*)"$/, "$1");   // "Copy as path" in Explorer puts it in quotes
    if (await change(chosen().target, file, path.at, "This picture could not be used.")) field.value = "";
    ready();
  }));

  const changed = el("div", { class: "wgroup changed" }), title = el("h2", {}, "Changed Icons");
  const list = () => {
    const all = Object.entries(kept.all?.icon_custom ?? {}), as = JSON.stringify([all, iconUrl("x", sharp(30)), devicePixelRatio, apps]);
    if (as === drawnAs) return;   // a button in it may have the keyboard
    drawnAs = as;
    changed.hidden = title.hidden = !all.length;
    changed.replaceChildren(...all.map(([target, file]) => {
      const name = apps.find((a) => a.target.toLowerCase() === target.toLowerCase())?.name ?? last(target).replace(/\.(exe|lnk)$/i, "");
      const b = el("button", { class: "btn", "aria-label": `Use the original icon of ${name}` }, "Use Original"), r = row(name, file, b);
      r.note.classList.add("cut"); r.note.title = file;
      r.node.firstChild.prepend(image(target));
      b.addEventListener("click", () => busy(b, async () => { if (await change(target, null, r.at, "The icon stays as it is. Try again.")) box.focus(); }));
      return r.node;
    }));
    portrait();
  };
  drawn("icon_custom", list);
  return [group(flip("icon_tiles", "Tiles for all other apps", "Apps without a Mac icon stand on a tile of the same shape.")), head("Change an Icon", "own picture"), group(which, path), title, changed];
}

// ---------- desktop and dock ----------
function dock() {
  const size = slide("icon_size", "Size of the Dock", 36, 72, (v) => `${v} pixels`), grow = slide("magnify", "Magnification", 0, 1, (v) => v ? "On" : "Off", { from: Boolean });
  const at = el("p", { class: "oops", role: "alert" });
  size.at = grow.at = at;
  const half = (name, s, a, b, key, also) => {
    const node = el("div", { class: "half" }, el("span", {}, name), s.node, el("span", { class: "ends", "aria-hidden": "true" }, el("span", {}, a), el("span", {}, b)));
    build.known.push({ page: build.page, name, words: `${name} ${also}`.toLowerCase(), node, key });
    return node;
  };
  const both = el("div", { class: "wgroup" }, el("div", { class: "halves" }, half("Size", size, "Small", "Large", "icon_size", "dock icons larger smaller"), half("Magnification", grow, "Off", "On", "magnify", "dock icons grow pointer")), at);
  const edit = deed("Edit Widgets\u2026", () => call("widgets_edit", { on: true, place: "desk" }), "The widgets cannot be edited right now. Try again.");
  const own = deedRow("Your widgets", "Add, move and remove them on the desktop.", edit, { also: "edit gallery arrange" });
  const style = pop("widget_style", "Widget style", "", [["auto", "Automatic"], ["color", "Full Color"], ["mono", "Monochrome"]], { also: "dim widgets colour tint" });
  const which = deed("Choose Apps\u2026", async () => way.go("Full-Size Apps"), ""), large = deedRow("Apps in full size", "", which, { also: "maximize maximise full screen choose whatsapp chrome claude" });
  drawn("open_large", (v) => { which.disabled = !v; large.node.classList.toggle("dim", !v); });
  drawn("desktop", (v) => { style.button.disabled = edit.disabled = !v; for (const r of [style, own]) r.node.classList.toggle("dim", !v); });
  return [head("Dock"), both,
    group(pop("dock_hide", "Automatically hide and show the Dock", "", [["never", "Never"], ["maximized", "For Maximized Windows"], ["always", "Always"]]),
      pop("genie", "Minimized window animation", "", [[true, "Genie Effect"], [false, "Windows Effect"]], { also: "minimize pour" })),
    group(flip("dock_date", "Show the date in the Dock", "", { also: "calendar" }), flip("dock_bin", "Show the Trash in the Dock", "", { also: "bin recycle" }),
      flip("hide_taskbar", "Hide the Windows taskbar", "It comes back when you switch this off or quit Mac_into_pc.")),
    head("Desktop"), group(flip("desktop_corner", "Show Desktop Corner", "A click in the lower right corner shows the desktop, the next one brings all back.", { also: "show desktop minimize all windows aside win d" }), flip("desktop", "Show items", "Mac icons in place of those of Windows, which are only hidden. No file is deleted.", { box: "On Desktop", also: "mac icons files hide" })),
    head("Widgets"), group(flip("widgets", "Show widgets", "Clock, calendar, weather and more, right on the wallpaper.", { box: "On Desktop", needs: ["desktop", "Widgets need the items on the desktop. Switch those on first."], also: "battery batteries reminders notes photos music now playing activity processor memory storage world currencies exchange rates files recent screen time usage shortcuts up next events" }), style, own),
    head("Windows", "windows & animations"), group(flip("open_large", "Open some apps in full size", "Browsers, chats, Claude and the others you choose. The green button makes them small again.", { also: "maximize maximise full screen fullscreen big large zoom start launch" }), large, flip("frames", "Mac look for windows", "Round corners, thin edges and plain title bars."), flip("lights", "Red, yellow and green buttons", "At the left of the title bar, to close, minimize and zoom.", { also: "close button traffic lights maximize" }),
      flip("caps", "Title bars for Chrome, Spotify and others", "Programs that draw their own bar get a Mac one on top, with the buttons at the left.", { needs: ["lights", "Needs the red, yellow and green buttons. Switch them on first."], also: "close button traffic lights left strip browser" }),
      flip("glassy", "Glass in File Explorer", "Where it still opens: Control Panel, zip files, phones.", { also: "windows transparent blur see through" })),
    words("Games, full-screen windows and programs that run as administrator stay as they are. All of it goes back to normal when you switch it off or quit Mac_into_pc."),
    head("Mission Control"), group(flip("mission", "Mission Control", "Win + Tab shows all windows side by side."), flip("switcher", "App switcher", "Alt + Tab shows the open apps in a row."))];
}

// ---------- apps in full size ----------
function largeApps() {
  const list = el("div", { class: "wgroup changed" }), at = el("p", { class: "oops", role: "alert" });
  let shows = [], had = "";
  const own = () => now("large_apps") ?? {};
  const put = () => { for (const { app, b } of shows) b.setAttribute("aria-checked", String(app.keys.map((k) => own()[k]).find((v) => v !== undefined) ?? app.usual)); };
  news.large = async () => {
    try {
      const apps = await call("large_apps"), as = JSON.stringify([apps, sharp(30), devicePixelRatio]);
      say(at, apps.length ? "" : "There is no app in the Dock and none is running.");
      list.hidden = !apps.length;
      if (as === had) return;   // a switch in it may have the keyboard
      had = as;
      shows = apps.map((app) => {
        const b = el("button", { class: "switch", role: "switch", "aria-checked": "false" }), r = row(app.name, "", b);
        r.node.firstChild.prepend(image(app.target));
        b.addEventListener("click", () => {
          const on = b.getAttribute("aria-checked") !== "true", all = { ...own(), ...Object.fromEntries(app.keys.map((k) => [k, on])) };
          b.setAttribute("aria-checked", String(on));
          save({ large_apps: all }, r.at);
        });
        return { app, b, node: r.node };
      });
      list.replaceChildren(...shows.map((s) => s.node));
      put();
    } catch (e) { say(at, why(e, "The apps could not be read.")); }
  };
  drawn("large_apps", put);
  return [words("When you open an app that is switched on here, its first window fills the screen. All others keep their own size."), list, at, words("An app that is not in the list appears here while it is open.")];
}

// ---------- menu bar ----------
function menubar() {
  const state = value({ role: "status" }), atlas = row("Atlas", "", state, { also: "dynamic island" });
  let there = null;
  const put = () => setText(state, there === undefined ? "Not Known" : kept.all && !now("island") ? "Not Checked" : there ? "Running Now" : "Not Running");
  news.island = async () => { try { there = await call("island"); } catch { there = undefined; } put(); };
  on("island-changed", (v) => { there = v; put(); });
  drawn("island", put);

  const open = deed("Edit Controls\u2026", () => call("open_panel", { view: "control", x: 99999 }), "Control Center did not open.");
  const at = el("p", { class: "oops", role: "alert" });
  open.at = at;
  const controls = el("div", { class: "wgroup set" }, el("div", { class: "addcard" }, el("div", {}, el("p", {}, "Add, move and remove the switches that stand in Control Center."), open), pieces()), at);
  build.known.push({ page: build.page, name: "Edit Controls", words: "edit controls add control center pieces", node: controls });
  const item = (name, icon, colour, button, also) => { const r = row(name, "", button, { sign: chip(icon, colour), also }); r.node.classList.add("free"); return r; };
  const sky = flip("bar_weather", "Weather", " ", { item: chip("cloud", "var(--blue)"), end: deed("Weather Options\u2026", async () => way.go("Weather"), ""), also: "place town temperature" }), shows = {};
  // Without a place there is nothing to show: the line under the name says so, and only then.
  for (const key of ["bar_weather", "weather_place"]) drawn(key, (v) => { shows[key] = v; const text = shows.bar_weather && !shows.weather_place ? "Choose a place in Weather Options first." : ""; setText(sky.note, text); sky.note.hidden = !text; });
  const list = group(item("Clock", "clock", "var(--grey)", deed("Clock Options\u2026", async () => way.go("Clock Options"), ""), "time 24-hour seconds"),
    flip("tray", "Tray icons", "", { item: chip("apps", "var(--blue)"), also: "small icons windows hidden" }),
    flip("bar_percent", "Battery percentage", "", { item: chip("battery", "var(--green)"), also: "charge level power show percent" }),
    flip("bar_numbers", "Processor and memory", "", { item: chip("chip", "var(--grey)"), also: "cpu percent busy" }), sky);
  list.classList.add("items");
  return [group(flip("app_menus", "Show menus of the app in front", "File, Edit, View and the others, next to its name.")),
    head("Menu Bar Controls"), controls, list,
    head("Control Center", "style panel"), group(picks("control_style", "Style", "", [["mac", "Mac", centers.mac()], ["horizon", "Horizon", centers.horizon()], ["aurora", "Aurora", centers.aurora()], ["deck", "Deck", centers.deck()]], { also: "control center" })),
    head("Dynamic Island", "atlas"), islandView(), group(flip("island", "Keep room for Atlas", "While Atlas runs, the middle of the menu bar stays free and nothing covers it."), atlas)];
}

// ---------- spotlight, keyboard ----------
const combo = (text) => text.split(" + ").map((k) => el("kbd", {}, k));
/** One shortcut; says so when a setting it needs is off. */
const keys = (name, text, need) => {
  const r = row(name, "", el("span", { class: "combo" }, ...combo(text)), { also: `shortcut key ${text}` });
  const state = {}, all = [need ?? []].flat();
  for (const k of all) drawn(k, (v) => { state[k] = v; setText(r.label, all.every((x) => state[x] !== false) ? name : `${name} (off)`); });
  return r;
};
/** The app listens to one of the two. */
const spotlight = () => { const r = keys("Open Spotlight", "Alt + Space"); drawn("win_key", (v) => r.node.querySelector(".combo").replaceChildren(...combo(v ? "Windows key" : "Alt + Space"))); return r; };
const search = () => [group(spotlight()), words("Spotlight finds apps, files and settings, and works out sums, units and currencies."),
  head("Applications", "spotlight & apps launchpad"), group(picks("apps_style", "Apps", "What the Apps icon in the Dock opens.", [["window", "Window (as on the Mac)", launcher(false)], ["full", "Full Screen", launcher(true)]]))];
const keyboard = () => [group(flip("win_key", "Windows key opens Spotlight", "Win + E and the other shortcuts keep working.")), head("Keyboard Shortcuts"),
  group(spotlight(), keys("Open the Finder", "Win + E", ["folders", "finder"]), keys("Next app", "Alt + Tab", "switcher"), keys("Mission Control", "Win + Tab", "mission"), keys("Quick Look at the selected file", "Space", "space_preview")),
  head("Screenshots"), group(flip("screenshots", "Take screenshots with Mac_into_pc", "They are saved in Pictures, in the folder Screenshots.", { also: "saved in capture picture screen" }),
    ...[["Picture of the whole screen", "Alt + Shift + 3"], ["Picture of an area", "Alt + Shift + 4"], ["Screenshot bar, with a window or a timer", "Alt + Shift + 5"], ["Whole screen, to the clipboard", "Ctrl + Alt + Shift + 3"], ["Area, to the clipboard", "Ctrl + Alt + Shift + 4"]].map(([name, text]) => keys(name, text, "screenshots")))];

// ---------- wallpaper, lock screen ----------
const picked = (v, label, art) => el("button", { class: "pick", "data-value": v }, art, el("span", { class: "of cut" }, label));
/** Our scenes as choices: { nodes, fill }. */
function scenes(both) {
  const mine = [], nodes = SCENES.map(({ id, name }) => { const art = el("span", { class: "art grey" }, ic("image")); mine.push({ id, art, both }); return picked("scene:" + id, name, art); });
  return { nodes, fill: () => fillSeats(mine) };
}
const sceneName = (v) => SCENES.find((s) => "scene:" + s.id === v)?.name;

function wallpaper() {
  const s = scenes(true), windows = picked("", "Windows Picture", el("span", { class: "art paper" }));
  const film = el("span", { class: "art grey" }, ic("image")), own = picked("own", "", film), add = el("button", { class: "pick add", title: "Choose a film or a picture" }, el("span", { class: "art grey" }, addPhoto(), el("span", {}, "Add Photo\u2026")));
  own.hidden = true;
  const at = el("p", { class: "oops", role: "alert" }), title = el("span", {}), what = value(), stage = el("span", { class: "art paper" });
  const isMine = (v) => !!v && !v.startsWith("scene:");
  /** In place of a film or picture that cannot be shown: never the Windows picture. */
  const blank = (art) => { if (!art) return; art.className = "art grey"; art.replaceChildren(ic("image")); };
  const view = (st) => { const n = st.what === "film" ? el("video", { src: filmUrl(st.v), muted: true, preload: "metadata" }) : el("img", { src: filmUrl(st.v), alt: "", draggable: "false" }); n.addEventListener("error", () => blank(n.parentElement)); return n; };
  const seat = { id: "", art: el("span", { class: "art grey" }) };
  let shown = "", last = null;
  const battery = flip("wallpaper_battery", "Move on battery too", "", { also: "energy power still" });
  const calm = group(flip("wallpaper_rest", "Move only on the lock screen", "On the desktop it comes to rest.", { also: "still stand live dynamic" }));
  const put = (st) => {
    last = st ?? last;
    const path = now("wallpaper") ?? "", moves = isMine(path) ? last?.what === "film" : !!path;
    hide([calm], !moves, stage);
    setText(what, isMine(path) ? moves ? "Film" : "Your Own" : moves ? "Dynamic" : "Still");
    const key = isMine(path) && last?.what ? `${last.what} ${last.v} ${path}` : path;
    if (key === shown) return;
    shown = key;
    stage.className = "art paper";
    if (isMine(path)) { if (last?.what) { film.replaceChildren(view(last)); stage.replaceChildren(view(last)); } else blank(stage); }
    else if (path) { seat.id = path.slice(6); delete seat.art.dataset.is; stage.replaceChildren(seat.art); fillSeats([seat]); }
    else stage.replaceChildren();
  };
  drawn("wallpaper", (v) => {
    if (isMine(v)) { own.hidden = false; own.dataset.value = own.title = v; setText(own.querySelector(".of"), v.split(/[\\/]/).pop()); own.setAttribute("aria-checked", "true"); }
    setText(title, isMine(v) ? v.split(/[\\/]/).pop() : sceneName(v) ?? "Windows Picture");
    put();
  });
  const strip = (...nodes) => el("div", { class: "strip" }, ...nodes);
  const set = radios("wallpaper", "gallery", [...s.nodes, windows, own], () => at, [head("Dynamic Wallpapers", "scenes moving"), strip(...s.nodes), head("Your Photos", "own film video picture"), strip(windows, own, add), at]);
  set.setAttribute("aria-label", "Wallpaper");
  add.addEventListener("click", () => busy(add, async () => {
    hush();
    try {
      const path = await call("pick_file", { kind: "both" });
      if (path) { draw("wallpaper", path); await save({ wallpaper: path }, at, "This file could not be used."); }
    } catch (e) { fail(at, e, "No file could be chosen. Try again."); }
    add.focus({ preventScroll: true });
  }));
  news.wall = async () => { s.fill(); if (seat.id) fillSeats([seat]); try { put(await call("wallpaper_state")); } catch { /* the sign stays */ } };
  on("wallpaper-changed", put);
  const first = el("div", { class: "set" }, el("div", { class: "line" }, el("span", { class: "say cut" }, title), what));
  return [el("div", { class: "present" }, stage, el("div", {}, el("div", { class: "wgroup" }, first, battery.node),
    el("div", { class: "deeds" }, deed("Screen Saver\u2026", async () => way.go("Screen Saver"), ""), deed("Lock Screen\u2026", async () => way.go("Lock Screen"), "")))),
    set, calm, words("Dynamic wallpapers move slowly and stand still while windows cover them. Mac_into_pc never changes your Windows picture.")];
}

function saver() {
  const s = scenes();
  let r;
  const set = radios("saver_scene", "picks views", [picked("wallpaper", "Your Wallpaper", el("span", { class: "art paper" })), ...s.nodes], () => r.at);
  r = wide("Behind the clock", "", set, { key: "saver_scene", also: "screen saver scene lock clock" });
  news.saver = s.fill;
  const begin = deed("Show Now", () => call("saver_begin"), "The clock did not start.");
  begin.at = r.at;
  return [group(r), el("div", { class: "deeds" }, begin)];
}
function lockscreen() {
  const times = [[0, "Never"], ...[2, 5, 10, 20, 30].map((n) => [n, `For ${n} minutes`])];
  const done = el("p", { class: "cap", role: "status" });
  const lock = deed("Use My Wallpaper", async () => { setText(done, ""); await call("lock_picture"); setText(done, "Your wallpaper is on the Windows lock screen now."); }, "Windows did not take the picture.");
  const show = deed("Show Now", () => call("saver_begin"), "The clock did not start."), choose = deed("Choose\u2026", async () => way.go("Screen Saver"), ""), what = value();
  drawn("saver_scene", (v) => setText(what, sceneName(v) ?? "Your Wallpaper"));
  const picture = deedRow("Windows lock screen", "It can show the same picture as your desktop.", lock, { also: "wallpaper picture sign-in" });
  picture.at.before(done);
  const needs = ["lock_live", ""];
  const begin = deed("Show Now", () => call("lock_begin"), "The lock screen did not start, and the PC is not locked."), test = deedRow("See it now", " ", begin, { also: "show now test preview lock pc" });
  const tell = () => { if (kept.all) setText(test.note, !now("lock_live") ? "Windows locks the PC at once." : now("lock_here") ? "The first key asks for Windows Hello or your PIN." : "The PC is locked with the first key."); };
  for (const key of ["lock_live", "lock_here"]) drawn(key, tell);
  return [head("Lock Screen", "live"), group(flip("lock_live", "Live lock screen", "Your moving wallpaper with a large clock. The PC is locked with the first key.", { also: "large clock moving wallpaper" }),
      flip("lock_here", "Sign in on this screen", "With Windows Hello or your PIN, in one step. The sign-in of Windows is the safer one.", { needs: ["lock_live", "Needs the live lock screen. Switch it on first."], also: "password unlock face fingerprint" }),
      flip("lock_music", "Show what is playing", "", { needs, also: "music media song player" }), flip("lock_notes", "Show the number of messages", "Never what they say.", { needs, also: "notifications count" }), test),
    head("Screen Saver"), group(pop("saver_minutes", "Start the screen saver when inactive", "", times, { other: (n) => n === 1 ? "For 1 minute" : `For ${n} minutes`, also: "idle clock not used" }), flip("saver_lock", "Require signing in after the screen saver", "If Windows refuses, or Mac_into_pc stops while the clock is up, the PC stays open.", { also: "password lock protect" })),
    words("Without signing in this screen does not protect the PC: any key opens it."),
    group(row("Screen saver", "", el("div", { class: "size" }, what, choose), { also: "scene clock behind" }), deedRow("Large clock", "Over a slowly moving picture.", show, { also: "show now screen saver test preview" })),
    head("Windows"), group(picture)];
}

// ---------- notifications, sound ----------
function notifications() {
  const state = value(), button = el("button", { class: "btn", hidden: true }), r = row("Access to notifications", " ", el("div", { class: "size" }, state, button), { also: "allow permission" });
  let access = null;
  const put = (v) => {
    access = v;
    setText(state, { allowed: "Allowed", denied: "Not Allowed", ask: "" }[v] ?? "Not Known");
    setText(r.note, { allowed: "Mac_into_pc lists them in Notification Center.", denied: "Windows keeps them back. You can change that in its settings." }[v] ?? "Windows asks whether Mac_into_pc may read them.");
    setText(button, { ask: "Allow\u2026", denied: "Open Windows Settings\u2026" }[v] ?? "Try Again");
    hide([button], v === "allowed", r.node);
  };
  news.notes = async () => { try { put((await call("notes")).access); say(r.at, ""); } catch (e) { put("unknown"); say(r.at, why(e, "Windows did not say whether Mac_into_pc may read notifications.")); } };
  on("notes-changed", (n) => { if (n?.access) put(n.access); });
  button.addEventListener("click", () => busy(button, async () => {
    say(r.at, "");
    try {
      if (access === "ask") put(await call("notes_ask"));
      else if (access === "denied") await call("launch", { target: "ms-settings:privacy-notifications" });
      else await news.notes();
    } catch (e) { fail(r.at, e, "Windows did not answer. Try again."); }
  }));
  return [head("Notification Center"), group(r, pop("banners", "Banners", "", [["mac", "Mac Style"], ["top_right", "Windows Style, Top Right"], ["windows", "Windows Style, Bottom Right"]], { also: "alert message new notification" }), flip("note_stacks", "Stack by app", "Notifications of one app lie on each other until you open them.", { also: "group" })),
    head("Application Notifications"), group(lead("Notifications of Single Apps", "apps", "var(--grey)", "ms-settings:notifications", "do not disturb focus"))];
}

function sound() {
  const vol = range("Output volume", 0, 100, (v) => `${v} percent`, { marks: 7 }), quiet = el("button", { class: "tick", role: "checkbox", "aria-checked": "false" });
  const level = row("Output volume", "", el("div", { class: "size vol" }, ic("volume0"), vol.node, ic("volume2")), { also: "loud quiet speaker" });
  const off = row("Mute", "", el("label", { class: "tickl" }, quiet, "Mute"), { also: "silent" });
  quiet.setAttribute("aria-label", "Mute"); setText(off.label, "Sound output");
  level.node.classList.add("wait");   // the search finds the rows before Windows has said how loud it is
  const title = head("Sound Effects");
  const put = (v) => {
    hide([level.node, off.node], !v, title);
    if (!v) return;
    level.node.classList.remove("wait");
    if (!isHeld("@volume")) vol.put(v.level);
    vol.node.classList.toggle("off", v.muted);
    quiet.setAttribute("aria-checked", String(v.muted));
  };
  const set = async (name, value, at) => { try { await call("set_control", { name, value }); say(at, ""); } catch (e) { fail(at, e, "Windows did not change the volume."); } };
  trickle(vol.input, "@volume", { show: () => vol.put(+vol.input.value), send: () => set("volume", +vol.input.value, level.at) });
  quiet.addEventListener("click", async () => { const v = quiet.getAttribute("aria-checked") !== "true"; quiet.setAttribute("aria-checked", String(v)); await set("muted", v, off.at); });
  on("status-changed", (s) => put(s?.volume));

  // ---- where it goes, and how loud each app is
  const at = el("p", { class: "oops", role: "alert" }), body = el("div", { class: "table" });
  let which = "outputs", outputs = [], apps = [], failed = false, drawnAs = "";
  const line = (kids, more) => el(more?.role ? "button" : "div", { class: "tr", ...more }, ...kids.map((k) => el("span", { class: "cut" }, k)));
  const table = () => {
    const as = JSON.stringify([which, failed, which === "outputs" ? outputs : apps]);
    if (as === drawnAs) return;
    drawnAs = as;
    const had = body.contains(document.activeElement) ? [...body.querySelectorAll("button, input")].indexOf(document.activeElement) : -1;
    const names = which === "outputs" ? ["Name", "Device"] : ["Name", "Volume"];
    const rows = which === "outputs" ? outputs.map((o, i) => {
      const [, name, device] = /^(.+?) \((.+)\)$/.exec(o.name) ?? [null, o.name, "Sound output"];
      const b = line([name, device], { role: "option", "aria-selected": String(o.current), tabindex: o.current || (!i && !outputs.some((x) => x.current)) ? "0" : "-1" });
      b.addEventListener("click", async () => { say(at, ""); try { await call("sound_set_output", { id: o.id }); await fill(); } catch (e) { fail(at, e, "Windows did not switch the sound output."); } });
      return b;
    }) : apps.map((a) => {
      const s = range(`Volume of ${a.name}`, 0, 100, (v) => `${v} percent`, { marks: 0 }), m = el("button", { class: "mute", "aria-label": `Mute ${a.name}`, "aria-pressed": String(a.muted) }, ic(a.muted ? "mute" : "volume2"));
      s.put(a.level); s.node.classList.toggle("off", a.muted);
      const tell = async (args) => { try { await call("sound_set_app", { id: a.id, level: null, muted: null, ...args }); say(at, ""); } catch (e) { fail(at, e, "Windows did not change the volume of this app."); } };
      trickle(s.input, "@" + a.id, { show: () => s.put(+s.input.value), send: () => { a.level = +s.input.value; tell({ level: a.level }); } });
      m.addEventListener("click", async () => { await tell({ muted: !a.muted }); await fill(); });
      return el("div", { class: "tr" }, el("span", { class: "cut" }, a.name), el("span", { class: "size" }, s.node, m));
    });
    if (failed && !rows.length) return body.replaceChildren();   // the sentence below says why
    const none = which === "outputs" ? "No sound output was found." : "No app plays sound right now.";
    body.replaceChildren(el("div", { class: "th", "aria-hidden": "true" }, ...names.map((n) => el("span", {}, n))), rows.length ? el("div", which === "outputs" ? { role: "listbox", "aria-label": "Sound outputs" } : { role: "group", "aria-label": "Volume of each app" }, ...rows) : el("p", { class: "none" }, none));
    if (had >= 0) body.querySelectorAll("button, input")[had]?.focus({ preventScroll: true });
  };
  const fill = async () => {
    try {
      if (which === "outputs") outputs = await call("sound_outputs"); else apps = await call("sound_apps");
      failed = false;
      say(at, "");
    } catch (e) { failed = true; say(at, why(e, which === "outputs" ? "Windows did not say where the sound goes." : "Windows did not say which apps play sound.")); }
    table();
  };
  body.addEventListener("keydown", (e) => {
    const all = [...body.querySelectorAll("[role=option]")], i = all.indexOf(document.activeElement), to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
    if (i < 0 || !all[to]) return;
    e.preventDefault(); all[to].focus();
  });
  const seg = el("div", { class: "seg", role: "radiogroup", "aria-label": "Output or apps" }, ...[["outputs", "Output"], ["apps", "Apps"]].map(([v, text]) => el("button", { role: "radio", "data-v": v, "aria-checked": String(v === which), tabindex: v === which ? "0" : "-1" }, text)));
  const turn = (b) => { which = b.dataset.v; for (const x of seg.children) { x.setAttribute("aria-checked", String(x === b)); x.tabIndex = x === b ? 0 : -1; } fill(); };
  seg.addEventListener("click", (e) => { const b = e.target.closest("[role=radio]"); if (b) turn(b); });
  seg.addEventListener("keydown", (e) => { if (!/^Arrow/.test(e.key)) return; e.preventDefault(); const b = [...seg.children].find((x) => x !== document.activeElement); b.focus(); turn(b); });
  news.sound = async () => { try { put((await call("status")).volume); } catch { put(null); } await fill(); };
  return [title, group(level, off, flip("hud", "Volume keys show the Mac sheet", "At the top right, in place of the sheet of Windows.", { also: "sound louder quieter mute speaker" })),
    head("Output & Apps", "speakers headphones sound output volume of each app"), el("div", { class: "wgroup outs" }, seg, body, at)];
}

// ---------- finder, weather ----------
const finder = () => [group(flip("finder", "Open folders in the Finder", "From the Dock, Spotlight and the menus. When this is off, File Explorer opens them."),
    flip("folders", "Finder instead of File Explorer", "With Win + E, and when another program opens a folder.", { needs: ["finder", "Needs the switch above. Switch it on first."], also: "win+e windows open folders" }),
    flip("open_save_mac", "Mac windows for Open and Save", "In other programs. The \u201c\u2026\u201d button there brings the window of Windows back.", { also: "open save as file dialog choose folder picker" })),
  group(picks("finder_view", "New windows show", "", [["icons", "Icons", views.icons()], ["list", "List", views.list()], ["columns", "Columns", views.columns()], ["gallery", "Gallery", views.gallery()]], { also: "view" })),
  group(flip("finder_hidden", "Show hidden files", "Ctrl + Shift + . in the Finder does the same."), flip("space_preview", "Quick Look with Space in File Explorer", "Select a file there or on the desktop and press Space.")),
  words("Files always open with their own programs.")];

function weather() {
  const remove = el("button", { class: "btn" }, "Remove"), here = row("", " ", remove);
  drawn("weather_place", (p) => {
    here.node.hidden = !p;
    setText(here.label, p?.name ?? ""); setText(here.note, p?.region ?? "");
    remove.setAttribute("aria-label", `Remove ${p?.name ?? "this place"}`);
  });
  remove.addEventListener("click", () => { draw("weather_place", null); field.focus(); save({ weather_place: null }, here.at); });

  const field = el("input", { class: "field", type: "text", placeholder: "Type a town", role: "combobox", "aria-expanded": "false", "aria-controls": "places", "aria-autocomplete": "list", autocomplete: "off", spellcheck: "false", maxlength: "80", "data-key": "weather_place" });
  const find = row("Find a place", "", field, { also: "town city location" }), list = el("div", { class: "found", id: "places", role: "listbox", "aria-label": "Places found", hidden: true });
  field.setAttribute("aria-labelledby", find.id);
  find.node.append(list);
  let turn = 0, timer = 0, hot = -1;
  const mark = (i) => {
    hot = i;
    [...list.children].forEach((b, n) => { b.classList.toggle("hot", n === i); b.setAttribute("aria-selected", String(n === i)); });
    i < 0 ? field.removeAttribute("aria-activedescendant") : field.setAttribute("aria-activedescendant", list.children[i].id);
    list.children[i]?.scrollIntoView({ block: "nearest" });
  };
  const fill = (places, choose) => {
    list.replaceChildren(...places.map((p, i) => el("button", { class: "row", role: "option", id: "place" + i, tabindex: "-1", onclick: () => choose(p) }, ic("place"), el("span", {}, p.name), el("span", { class: "cap cut" }, p.region))));
    list.hidden = !places.length;
    field.setAttribute("aria-expanded", String(!list.hidden));
    mark(places.length ? 0 : -1);
  };
  const clear = () => { turn++; clearTimeout(timer); fill([]); };
  const choose = (p) => { clear(); field.value = ""; field.focus(); draw("weather_place", p); save({ weather_place: p }, find.at); };
  const ask = async () => {
    const n = ++turn, q = field.value.trim();
    say(find.at, "");
    if (!q) return fill([]);
    try {
      const places = await call("weather_find", { q });
      if (n !== turn) return;
      fill(places, choose);
      if (!places.length) say(find.at, "No place with that name was found.");
    } catch (e) { if (n === turn) { fill([]); say(find.at, why(e, "Places could not be looked up. Check the internet connection.")); } }
  };
  field.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(ask, 300); });
  field.addEventListener("keydown", (e) => {
    const n = list.children.length, by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (by && n) { e.preventDefault(); mark((hot + by + n) % n); }
    else if (e.key === "Enter") { e.preventDefault(); if (hot >= 0) list.children[hot].click(); else { clearTimeout(timer); ask(); } }
    else if (e.key === "Escape" && field.value) { e.preventDefault(); clear(); field.value = ""; say(find.at, ""); }
  });
  return [group(here, find), group(pop("fahrenheit", "Temperature", "", [[false, "Celsius (\u00b0C)"], [true, "Fahrenheit (\u00b0F)"]], { also: "degrees units" })), words("Only the place you type or choose is sent to Open-Meteo. Your location is not used.")];
}

// ---------- the list ----------
/** name; sign, colour: at the side. gap: a little air above. inside: the page it is reached from. sheet: it lies over that page.
 *  bare: its card has the name already. asks: of `news`, when it is looked at. */
export const PAGES = [
  { name: "Account", make: account, bare: true, user: true },
  { name: "General", sign: "settings", colour: "var(--grey)", make: general, bare: true },
  { name: "Accessibility", sign: "access", colour: "var(--blue)", make: access, bare: true },
  { name: "Appearance", sign: "half", colour: "#0b0b0c", make: appearance, asks: ["glass", "packs"] },
  { name: "Desktop & Dock", sign: "dock", colour: "#0b0b0c", make: dock },
  { name: "Menu Bar", sign: "toggles", colour: "var(--grey)", make: menubar, asks: ["island"] },
  { name: "Spotlight", sign: "search", colour: "var(--grey)", make: search },
  { name: "Wallpaper", sign: "flower", colour: "var(--cyan)", make: wallpaper, asks: ["wall"] },
  { name: "Notifications", sign: "bell", colour: "var(--red)", make: notifications, asks: ["notes"], gap: true },
  { name: "Sound", sign: "volume", colour: "var(--pink)", make: sound, asks: ["sound"] },
  { name: "Lock Screen", sign: "lock", colour: "#0b0b0c", make: lockscreen, gap: true },
  { name: "Keyboard", sign: "keyboard", colour: "var(--grey)", make: keyboard },
  { name: "Finder", sign: "folder", colour: "var(--blue)", make: finder, gap: true },
  { name: "Weather", sign: "cloud", colour: "var(--blue)", make: weather },
  { name: "About", sign: "laptop", colour: "var(--grey)", make: about, inside: "General", asks: ["about"] },
  { name: "Software Update", sign: "update", colour: "var(--grey)", make: update, inside: "General" },
  { name: "Login Items", sign: "login", colour: "var(--grey)", make: login, inside: "General" },
  { name: "Date & Time", sign: "date", colour: "var(--blue)", make: date, inside: "General" },
  { name: "Icons", sign: "grid", colour: "var(--purple)", make: icons, inside: "Appearance", asks: ["apps"] },
  { name: "Full-Size Apps", sign: "grid", colour: "#0b0b0c", make: largeApps, inside: "Desktop & Dock", asks: ["large"] },
  { name: "Clock Options", sign: "clock", colour: "var(--grey)", make: () => [clock()], inside: "Menu Bar", sheet: true },
  { name: "Screen Saver", sign: "image", colour: "var(--cyan)", make: saver, inside: "Wallpaper", sheet: true, asks: ["saver"] },
];
/** Names that pages had before: the page they are on now, and the head over them. */
export const OLD = {
  "Control Center": ["Menu Bar", "Control Center"], "Dynamic Island": ["Menu Bar", "Dynamic Island"], "Spotlight & Apps": ["Spotlight"], "Screenshots": ["Keyboard", "Screenshots"],
  "Windows & Animations": ["Desktop & Dock", "Windows"], "Dock": ["Desktop & Dock", "Dock"], "Widgets": ["Desktop & Dock", "Widgets"], "Mission Control": ["Desktop & Dock", "Mission Control"],
};

// The only door to the Rust side. Without Tauri (a browser, the screenshot tool) it answers from the sample data below.
const T = window.__TAURI__;
export const live = !!T;
const base = "http://vt.localhost";
const q = (o) => new URLSearchParams(o).toString();

export const call = (name, args = {}) => live ? T.core.invoke(name, args) : Promise.resolve(mock(name, args));
/** Listeners of one event run in the order they were added, dress() before all others. Tauri alone promises no order.
 *  Returns a promise that ends when events really arrive. It never fails. */
// Without a target Tauri also delivers what was sent to another window: one drop would act in every Finder window.
const only = live ? { target: T.webviewWindow.getCurrentWebviewWindow().label } : undefined;
export const on = (name, fn, first = false) => {
  if (!listeners[name]) {
    listeners[name] = [];
    ready[name] = live ? Promise.resolve(T.event.listen(name, (e) => tellAll(name, e.payload), only)).catch((e) => console.error("listen", name, e)) : Promise.resolve();
  }
  first ? listeners[name].unshift(fn) : listeners[name].push(fn);
  return ready[name];
};
const listeners = {}, ready = {};
// One broken listener must not silence the others.
const tellAll = (name, payload) => { for (const f of [...listeners[name] ?? []]) try { f(payload); } catch (e) { reportError(e); } };
/** The icon of an app in the icon style of the settings. The number in v changes with those settings: build the address anew after settings-changed. */
export const iconUrl = (target, size = 64) => live ? `${base}/icon?${q({ target, size })}&v=${iconTurn}` : tile(target);
/** The size to ask an icon for when it is drawn `css` wide: its true pixels on this screen. Any other size is shrunk once more by the browser and gets soft. */
export const sharp = (css) => Math.min(1024, Math.max(16, Math.round(css * devicePixelRatio)));
let iconTurn = 0;
const turnOf = (s) => [...JSON.stringify([s.icon_style, s.icon_pack, s.icon_tiles, s.icon_custom, s.icon_style === "tinted" && (s.accent === "wallpaper" ? l?.accent : s.accent)])].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
/** A picture by its Mac name from the icon pack ("Finder", "Trash Full", "Launch Pad", "logo"). 404 without a pack: draw your own then. */
/** A window that was just made is kept out of sight until this: what the page has built so far is painted. */
export async function drawn() {
  await Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise((r) => setTimeout(r, 120))]);
  call("window_drawn").catch(() => {});
}
export const packUrl = (name, size = 128) => live ? `${base}/pack?${q({ name, size })}&v=${iconTurn}` : P.has("pack") ? tile(name) : "/__none";
export const noteIconUrl = (app) => live ? `${base}/note?${q({ app })}` : tile(app);
export const thumbUrl = (path, size = 256) => live ? `${base}/thumb?${q({ path, size })}` : tile(path);
/** The film or picture that the setting `wallpaper` names. */
export const filmUrl = (v = 0) => live ? `${base}/film?v=${v}` : "/__wall.jpg";
/** The wallpaper of Windows as it is, not blurred. */
export const wallUrl = (v = 0) => live ? `${base}/wallpaper?sharp=1&v=${v}` : "/__wall.jpg";
export const fileUrl = (v = Date.now()) => live ? `${base}/file?v=${v}` : "/__wall.jpg";
export const peekUrl = (hwnd, v = Date.now()) => live ? `${base}/peek?hwnd=${hwnd}&v=${v}` : tile("w" + hwnd);
export const trayUrl = (id, v) => live ? `${base}/tray?${q({ id })}&v=${v}` : tile(id);
export const shotUrl = (which, v) => live ? `${base}/shot?which=${which}&v=${v}` : "/__wall.jpg";
export const wallpaperUrl = () => live ? `${base}/wallpaper?blur=1` : "/__wall.jpg";

/** Darkens an accent until white text on it reaches 4.5:1. */
export function readable(rgb) {
  const lum = (c) => c.map((v) => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((a, v, i) => a + v * [.2126, .7152, .0722][i], 0);
  for (let k = 1; ; k -= .03) {
    const c = rgb.map((v) => Math.round(v * k));
    if (1.05 / (lum(c) + .05) >= 4.55 || k < .05) return c;
  }
}

/** Applies theme, skin and wallpaper light to <html>, now and on every change. Fails when the first read fails: call it again then. */
let s, l, heard;
const apply = () => {
  if (s) iconTurn = turnOf(s);
  if (!s || !l) return;
  const root = document.documentElement;
  root.dataset.theme = s.theme === "auto" ? (l.dark ? "dark" : "light") : s.theme;
  root.dataset.skin = s.skin; root.dataset.amount = s.glass_amount ?? 50; root.toggleAttribute("data-clear", !!s.window_glass);
  relight();
};
/** The light again, for the tone of ink that <html> has now: on glass that is not the theme but what lies behind. */
export const relight = () => {
  if (!s || !l) return;
  const root = document.documentElement, m = /^#(..)(..)(..)$/.exec(s.accent);
  const rgb = m ? m.slice(1).map((h) => parseInt(h, 16)) : l.accent;
  root.style.setProperty("--tint-rgb", rgb.join(" ")); root.style.setProperty("--lit-rgb", readable(rgb).join(" "));
};
export async function dress() {
  // Listen before reading, or a change in between is lost. What an event brought is newer than any answer still on its way.
  await (heard ??= Promise.all([on("settings-changed", (v) => { s = v; apply(); }, true), on("look-changed", (v) => { l = v; apply(); }, true)]));
  if (!s) { const v = await call("get_settings"); s ??= v; }
  if (!l) { const v = await call("look"); l ??= v; }
  apply();
  return { settings: () => s, look: () => l };
}

/** dress() that tries again after 1, 2, 4 ... 30 s until it works. The page is usable meanwhile. */
export async function keepDressing() {
  for (let s = 1; ; s = Math.min(30, s * 2)) {
    try { return await dress(); } catch (e) { console.warn("dress", e); }
    await new Promise((r) => setTimeout(r, s * 1000));
  }
}

// ---------- sample data (browser only) ----------
export const emitMock = tellAll;
const P = new URLSearchParams(location.search);
const colors = ["#3a6ea5", "#c2571a", "#2f7d4f", "#8a3ea8", "#b8860b", "#a83250", "#2b7a78", "#5a5f73"];
function tile(s) {
  const n = [...String(s)].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7), ch = (String(s).split(/[\\/!]/).pop() || "?")[0].toUpperCase();
  return "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect x="6.25" y="6.25" width="51.5" height="51.5" rx="13" fill="${colors[n % 8]}"/><text x="32" y="43" font-family="Segoe UI" font-size="30" font-weight="600" fill="#fff" text-anchor="middle">${ch}</text></svg>`);
}
const w = (hwnd, title, exe, app_name, focused = false, minimized = false) => ({ hwnd, title, exe, aumid: "", app_name, target: exe, minimized, maximized: false, focused });
const wins = [w(11, "Site plan, revision C.rvt", "C:\\Apps\\Revit.exe", "Revit", true), w(12, "Quarterly notes.docx", "C:\\Apps\\Word.exe", "Word"), w(13, "Inbox", "C:\\Apps\\Chrome.exe", "Chrome"), w(14, "Weather for Saturday", "C:\\Apps\\Chrome.exe", "Chrome", false, true), w(15, "Terminal", "C:\\Apps\\Terminal.exe", "Terminal")];
const pin = (id, name, target, kind = "app") => ({ id, name, target, kind });
const mockSettings = { theme: P.get("theme") ?? "dark", skin: P.get("skin") ?? "glass", glass_amount: +(P.get("amount") ?? 50), window_glass: P.has("clear"), controls: [], desktop_corner: true, open_save_mac: true, open_large: true, large_apps: {}, accent: P.get("accent") ?? "#3478f6", hide_taskbar: true, win_key: false, space_preview: true, autostart: false, magnify: true, icon_size: 54, dock_hide: "maximized", clock24: false, clock_seconds: false, welcomed: !P.has("welcome"), tray: true, bar_numbers: P.has("numbers"), bar_weather: P.has("barweather"), bar_percent: P.has("barpercent"),screenshots: true, dock_date: true, dock_bin: true, weather_place: P.has("noplace") ? null : { name: "Rajkot", region: "Gujarat, India", lat: 22.29, lon: 70.79, zone: "Asia/Kolkata" }, fahrenheit: P.has("f"), mac: true, control_style: P.get("style") ?? "mac", banners: "mac", note_stacks: !P.has("nostacks"), icon_style: P.get("icons") ?? "default", icon_pack: "auto", icon_tiles: true, icon_custom: {}, apps_style: "window", app_menus: true, genie: true, lights: true, island: true,
  finder: true, finder_view: P.get("view") ?? "icons", finder_hidden: false, frames: true, cursor: true, wallpaper: P.get("wallpaper") ?? "", wallpaper_battery: false, saver_minutes: 10, saver_lock: false, saver_scene: "wallpaper", lock_live: true, lock_here: false, lock_music: true, lock_notes: true, wallpaper_rest: false, mission: true, switcher: true, caps: true, folders: true, desktop: true, widgets: true, widget_style: P.get("widgetstyle") ?? "auto", hud: true, glassy: true,
  pins: [pin("p1", "File Explorer", "C:\\Windows\\explorer.exe"), pin("p2", "Chrome", "C:\\Apps\\Chrome.exe"), pin("p3", "Word", "C:\\Apps\\Word.exe"), pin("p4", "Revit", "C:\\Apps\\Revit.exe"), pin("p5", "Spotify", "C:\\Apps\\Spotify.exe"), pin("p6", "Downloads", "C:\\Users\\me\\Downloads", "folder")] };
const now = 1797900000;
const item = (name, kind, size, ago, is_dir = false) => ({ path: "C:\\Users\\me\\Downloads\\" + name, name, kind, is_dir, size, modified: now - ago });
const files = [item("Lease draft v4.pdf", "pdf", 482113, 300), item("IMG_2041.jpg", "image", 3811204, 4000), item("Drawings", "folder", 0, 9000, true), item("walkthrough.mp4", "video", 91220411, 20000), item("prices.csv", "text", 20411, 86400), item("Interview take 2.m4a", "audio", 7120331, 90000), item("setup-tools.exe", "other", 55220331, 190000), item("Invoice 0117.pdf", "pdf", 99120, 260000)];
const mockStatus = { battery: P.has("desktop") ? null : { percent: 64, charging: false, minutes_left: 171 }, wifi: P.has("cable") ? { available: true, on: true, ssid: null, signal: null } : { available: true, on: true, ssid: "Home 5G", signal: 82 }, ethernet: P.has("cable") ? P.get("cable") !== "off" : null, bluetooth: { available: true, on: false }, volume: { level: 45, muted: false, device: "Speakers (Realtek Audio)" }, brightness: P.has("desktop") ? null : 70, dark_mode: true, keep_awake: false, hardware: { cpu: 17, mem_percent: 61, mem_used_gb: 9.8, mem_total_gb: 15.6 }, media: P.has("quiet") ? null : { title: "Night Drive", artist: "The Long Weekend", app: "Spotify", playing: true, position_s: 82, duration_s: 205, art: P.has("art") ? tile("Night Drive") : null } };
const mockNets = [["Home 5G", 4, true, true], ["Studio Upstairs", 3, true], ["Blue Door", 4], ["Cardinal Books", 4], ["Corner Bakery Guests", 3, false, false, false], ["Elm Street 12", 3], ["Harbour Office", 2], ["Juniper", 2], ["Maple Dental Reception and Waiting Room", 2], ["Northside", 1], ["Pine Loft", 1], ["Quarry House", 1]].map(([name, bars, known = false, connected = false, secure = true]) => ({ name, bars, secure, known, connected }));
const mockGrid = { order: [], folders: P.has("folders") ? [{ id: "f1", name: "Drawing", items: ["AutoCAD", "Revit", "SketchUp", "Blender", "Figma"].map((n) => "shell:AppsFolder\\" + n) }] : [] };
const mockApps = [["Chrome", 80, false], ["Spotify", 45, false], ["Zoom", 100, true]].map(([name, level, muted]) => ({ id: name, name, exe: `C:\\Apps\\${name}.exe`, level, muted }));
const mockOutputs = [{ id: "o1", name: "Speakers (Realtek Audio)", current: true }, { id: "o2", name: "WH-1000XM4", current: false }];
const note = (id, app, title, body, ago) => ({ id, app, app_id: app, title, body, time: Date.now() - ago * 60000 });
const mockNotes = [note(9, "WhatsApp", "Sam", "Are we still on for lunch at one?", 1), note(8, "WhatsApp", "Site team", "Photos from this morning are in the folder.", 14), note(7, "WhatsApp", "Sam", "Bring the drawings please", 22), note(6, "Mail", "Lease draft v4", "Two small changes on page 3, the rest is ready to sign. Can you look today so that we can send it before five?", 41), note(5, "Calendar", "Design review", "Starts in 10 minutes", 64)];
const mockWeather = () => { const two = (n) => String(n).padStart(2, "0"); return { place: mockSettings.weather_place, at: now, temp: 21.4, feels: 20.1, code: +(P.get("code") ?? 2), day: !P.has("night"), humidity: 48, wind: 11.2, wind_from: 40, rain_chance: 10, uv: 5.1,
  hours: Array.from({ length: 24 }, (_, i) => ({ time: `2026-12-${22 + Math.floor((14 + i) / 24)}T${two((14 + i) % 24)}:00`, temp: 21 - 5 * Math.sin(i / 24 * Math.PI) + (i % 3) * .3, code: [2, 1, 0, 0, 3, 61][Math.floor(i / 4)], rain: i > 19 ? 60 : 0, day: (14 + i) % 24 > 6 && (14 + i) % 24 < 18 })),
  days: Array.from({ length: 7 }, (_, i) => ({ date: `2026-12-${22 + i}`, code: [2, 0, 0, 3, 61, 80, 1][i], max: 28 - i % 4, min: 13 + i % 3, rain: [10, 0, 0, 20, 70, 40, 5][i], sunrise: `2026-12-${22 + i}T07:21`, sunset: `2026-12-${22 + i}T18:09` })) }; };
const appNames = ["Calculator", "Calendar", "Camera", "Chrome", "Clock", "Excel", "File Explorer", "Figma", "Mail", "Maps", "Notepad", "OneNote", "Paint", "Photos", "PowerPoint", "Revit", "Settings", "SketchUp", "Slack", "Snipping Tool", "Spotify", "Terminal", "Visual Studio Code", "Word", "Xbox", "Zoom", "AutoCAD", "Blender", "Discord", "Edge", "Lightroom", "Media Player", "Store", "Teams", "Tips", "Voice Recorder", "Weather", "WhatsApp"].sort();
function mockSearch(s) {
  s = s.trim(); if (!s) return [];
  if (/^[\d\s.+*/()-]+$/.test(s)) return [{ kind: "calc", title: "1,284.5", subtitle: s, target: "1284.5", score: 1 }];
  const r = []; const m = /^(\d+) (\w+) to (\w+)$/.exec(s);
  if (m) r.push({ kind: "convert", title: `3,131.23 ${m[3].toUpperCase()}`, subtitle: `${m[1]} ${m[2].toUpperCase()}, European Central Bank rate of 21 December`, target: "3131.23", score: 1 });
  for (const n of appNames) if (n.toLowerCase().includes(s.toLowerCase())) r.push({ kind: "app", title: n, subtitle: "App", target: "shell:AppsFolder\\" + n, score: .9 });
  for (const f of files) if (f.name.toLowerCase().includes(s.toLowerCase())) r.push({ kind: f.is_dir ? "folder" : "file", title: f.name, subtitle: "Downloads", target: f.path, score: .6, modified: f.modified, size: f.size });
  r.push({ kind: "setting", title: "Display settings", subtitle: "Windows settings", target: "ms-settings:display", score: .3 }, { kind: "web", title: `Search the web for \u201c${s}\u201d`, subtitle: "Opens your browser", target: "https://www.google.com/search?q=" + encodeURIComponent(s), score: 0 });
  return r.slice(0, 9);
}
/** Sample answers of a page: { command: (args) => answer }, filled by its own sample.js when it is not `live`. */
export const samples = {};
function mock(name, a) {
  if (samples[name]) return samples[name](a);
  switch (name) {
    case "get_settings": return structuredClone(mockSettings);
    case "set_settings": Object.assign(mockSettings, a.patch); emitMock("settings-changed", structuredClone(mockSettings)); return structuredClone(mockSettings);
    case "look": return { accent: [150, 122, 240], bar_color: P.has("bar") ? P.get("bar").split(",").map(Number) : null, dark: true, scale: 1.5, wallpaper: 1 };
    case "status": return structuredClone(mockStatus);
    case "set_control": { const v = a.value; const S = mockStatus; ({ volume: () => S.volume.level = v, muted: () => S.volume.muted = v, brightness: () => S.brightness = v, wifi: () => S.wifi.on = v, bluetooth: () => S.bluetooth.on = v, dark: () => S.dark_mode = v, awake: () => S.keep_awake = v, media: () => { if (v === "playpause") S.media.playing = !S.media.playing; } })[a.name]?.(); emitMock("status-changed", structuredClone(S)); return null; }
    case "wifi_networks": return structuredClone(P.get("wifi") ? { state: P.get("wifi"), busy: false, ethernet: mockStatus.ethernet, nets: [] } : { state: mockStatus.wifi.on ? "on" : "off", busy: false, ethernet: mockStatus.ethernet, nets: mockStatus.wifi.on ? mockNets.map((n) => ({ ...n, connected: n.connected && !!mockStatus.wifi.ssid })) : [] });
    case "wifi_join": for (const n of mockNets) n.connected = n.name === a.name; mockStatus.wifi.ssid = a.name; emitMock("status-changed", structuredClone(mockStatus)); return null;
    case "windows": return wins; case "front": return P.has("nofront") ? null : wins[0];
    case "dock_items": { const it = mockSettings.pins.map((p) => ({ ...p, pinned: true, windows: wins.filter((x) => x.target === p.target) })); it.splice(it.findIndex((x) => x.kind === "folder"), 0, { id: "r1", name: "Terminal", target: "C:\\Apps\\Terminal.exe", kind: "app", pinned: false, windows: [wins[4]] }); return it; }
    case "dock_unpin": mockSettings.pins = mockSettings.pins.filter((p) => p.id !== a.id); emitMock("windows-changed", null); return null;
    case "dock_reorder": mockSettings.pins.sort((x, y) => a.ids.indexOf(x.id) - a.ids.indexOf(y.id)); return null;
    case "folder_items": return files.slice(0, a.limit); case "search": return mockSearch(a.q).filter((h) => !a.kinds?.length || a.kinds.includes(h.kind));
    case "apps": return appNames.map((n) => ({ name: n, target: "shell:AppsFolder\\" + n }));
    case "quicklook_current": { const f = files.find((x) => x.kind === (P.get("kind") ?? "image")) ?? files[1]; return { ...f, opens_with: { image: "Photos", pdf: "Google Chrome", text: "Notepad", video: "Media Player", audio: "Media Player" }[f.kind] ?? null, text: f.kind === "text" ? "item,unit,price\nCement,bag,410\nSand,tonne,1650\nSteel 12 mm,kg,62\n" : null, children: f.is_dir ? 14 : null, width: f.kind === "image" ? 3840 : null, height: f.kind === "image" ? 2160 : null }; }
    case "grid_get": return structuredClone(mockGrid); case "grid_set": Object.assign(mockGrid, a.grid); return structuredClone(mockGrid);
    case "window_top": return false; case "bin_state": return P.has("emptybin") ? { items: 0, bytes: 0 } : { items: 12, bytes: 48211204 };
    case "sound_apps": return P.has("silent") ? [] : structuredClone(mockApps);
    case "sound_set_app": { const x = mockApps.find((y) => y.id === a.id); if (a.level != null) x.level = a.level; if (a.muted != null) x.muted = a.muted; return null; }
    case "sound_outputs": return structuredClone(mockOutputs); case "sound_set_output": for (const o of mockOutputs) o.current = o.id === a.id; return null;
    case "tray_items": return P.has("notray") ? [] : ["OneDrive - Up to date", "Slack", "Realtek HD Audio Manager", "Steam", "Docker Desktop is running"].map((tip, i) => ({ id: "t" + i, tip, exe: `C:\\Apps\\${tip.split(" ")[0]}.exe`, v: 1 }));
    case "weather_now": return mockSettings.weather_place ? mockWeather() : null;
    case "notes": return P.has("noaccess") ? { access: P.get("noaccess") || "ask", items: [] } : { access: "allowed", items: P.has("nonotes") ? [] : structuredClone(mockNotes) };
    case "notes_ask": return "allowed";
    case "note_clear": case "notes_clear": { const keep = mockNotes.filter((n) => name === "note_clear" ? n.id !== a.id : a.app_id != null && n.app_id !== a.app_id); mockNotes.splice(0, 99, ...keep); emitMock("notes-changed", { access: "allowed", items: structuredClone(mockNotes) }); return null; }
    case "banner_current": return { note: mockNotes[0], room: 220 };
    case "large_apps": return [["Chrome", 1], ["Word", 1], ["Revit"], ["Spotify"], ["Terminal"], ["WhatsApp", 1], ["Claude", 1], ["Visual Studio Code", 1], ["Figma", 1]].map(([name, usual]) => ({ name, target: `C:\\Apps\\${name}.exe`, keys: [name.toLowerCase()], usual: !!usual }));
    case "icon_packs": return [{ name: "macOS Tahoe 26", path: "C:\\Users\\me\\Downloads\\icons\\macOS Tahoe 26" }];
    case "island": return P.has("noisland") ? null : { x: Math.round(innerWidth / 2 - 190), w: 380 };
    case "weather_find": return a.q.trim() ? [{ name: "Rajkot", region: "Gujarat, India", lat: 22.29, lon: 70.79, zone: "Asia/Kolkata" }, { name: "Rajkot", region: "Uttar Pradesh, India", lat: 26.4, lon: 81.1, zone: "Asia/Kolkata" }] : [];
    case "shot_current": return { v: 1, copy: false, w: innerWidth, h: innerHeight, bar: P.has("bar"), windows: [{ title: "Notes", x: 120, y: 90, w: 520, h: 380 }, { title: "Site plan", x: 420, y: 60, w: 700, h: 500 }] }; case "shot_card": return { v: 1, path: "C:\\Users\\me\\Pictures\\Screenshots\\Screenshot 1.png", w: 1600, h: 900 };
    default: (window.__calls ??= []).push([name, a]); return null;
  }
}
if (!live && !P.has("nowall")) document.documentElement.style.background = "url(/__wall.jpg) center / cover fixed";

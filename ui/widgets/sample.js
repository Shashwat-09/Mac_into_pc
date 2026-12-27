// Sample answers for the widgets without Tauri. ?widgets=clock:s,weather:m puts these on the desktop, ?widgets=none none.
import { samples, emitMock } from "../bridge.js";
const P = new URLSearchParams(location.search), wish = P.get("widgets");
const at = (i) => ({ x: (i % 2) * 4, y: Math.floor(i / 2) * 2 });
let n = 0; const make = (kind, size, place, more = {}) => ({ id: "w" + ++n, kind, size, place, x: 0, y: 0, opt: {}, ...more });
let items = wish === "none" ? [] : wish ? wish.split(",").map((w, i) => { const [k, s = "s"] = w.split(":"); return make(k, s, "desk", at(i)); })
  : [make("calendar", "s", "desk"), make("weather", "s", "desk", { x: 2 }), make("batteries", "m", "desk", { y: 2 })];
items.push(...(P.has("noside") ? [] : [make("calendar", "s", "side"), make("clock", "s", "side"), make("weather", "m", "side")]));
let reminders = P.has("noreminders") ? [] : [["Send the revised drawings", 0], ["Call the surveyor", 0], ["Book the site visit for Thursday", 0], ["Renew the parking permit", 0], ["Order door samples", 0]].map(([text, done], i) => ({ id: "r" + i, text, done }));
const state = (id) => structuredClone({ items, reminders, others: [], id });
samples.widgets_get = () => state();
samples.widgets_do = ({ what, item, id, ids, reminder }) => {
  if (window.__fail) throw window.__fail;
  if (what === "put") { const i = { ...item, id: item.id || "w" + ++n }; const k = items.findIndex((x) => x.id === i.id); k < 0 ? items.push(i) : items[k] = i; id = i.id; }
  else if (what === "remove") items = items.filter((x) => x.id !== id);
  else if (what === "order") items = [...items.filter((x) => !ids.includes(x.id)), ...ids.map((k) => items.find((x) => x.id === k)).filter(Boolean)];
  else if (what === "remind") { const r = { ...reminder, id: reminder.id || "r" + ++n }, k = reminders.findIndex((x) => x.id === r.id); k < 0 ? reminders.push(r) : reminders[k] = r; id = r.id; }
  else if (what === "forget") reminders = reminders.filter((x) => x.id !== id);
  emitMock(what === "remind" || what === "forget" ? "reminders-changed" : "widgets-changed", what === "remind" || what === "forget" ? structuredClone(reminders) : state());
  return state(id);
};
samples.widget_devices = () => P.has("nodevices") ? [] : [{ name: "WH-1000XM4", kind: "headphones", percent: 80 }, { name: "MX Master 3S", kind: "mouse", percent: 45 }, { name: "Keyboard K380", kind: "keyboard", percent: 12 }];
samples.widget_disks = () => [{ name: "OS", path: "C:\\", free: 212e9, total: 512e9 }];
samples.widget_photos = () => ({ folder: "C:\\Users\\me\\Pictures", name: "Pictures", paths: P.has("nophotos") ? [] : ["IMG_2041.jpg", "IMG_2042.jpg", "IMG_2043.jpg"].map((f) => "C:\\Users\\me\\Pictures\\" + f) });
// The app draws these itself; here stands only where the picture would be.
samples.widget_card = ({ item }) => { const [w, h] = { s: [164, 164], m: [344, 164], l: [344, 344] }[item.size];
  return { image: "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="${w}" height="${h}" rx="24" fill="#d8e6f1"/><text x="${w / 2}" y="${h / 2}" text-anchor="middle" font-family="Segoe UI" font-size="15" fill="#1b2e40">${item.kind}</text></svg>`), next: null, parts: [{ button: item.kind === "water", r: [0, 0, w, h], text: item.kind }] }; };
samples.widget_tap = () => "";
samples.widgets_edit = ({ on, place }) => { emitMock("widgets-edit", { on, place: place ?? "desk" }); return null; };
// Today until the hour of the clock, busiest in the morning.
samples.widget_screen_time = () => {
  if (P.has("noscreen")) return { since: null, today: { seconds: 0, hours: Array(24).fill(0), apps: [] }, week: [] };
  const now = new Date(), hours = Array.from({ length: 24 }, (_, h) => h < 8 || h > now.getHours() ? 0 : [2700, 3300, 1500, 3500, 600, 2900, 3100, 1200][h % 8]), seconds = hours.reduce((a, b) => a + b, 0);
  const apps = [["Revit", .42], ["Chrome", .27], ["Outlook", .14], ["Finder", .06], ["Spotify", .04]].map(([name, p]) => ({ name, target: name, seconds: Math.round(seconds * p) }));
  const week = [6, 5, 4, 3, 2, 1, 0].map((d) => { const t = new Date(now); t.setDate(t.getDate() - d); return { date: `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`, seconds: d ? [21000, 9000, 26000, 24000, 30500, 27500][d - 1] : seconds }; });
  return { since: week[0].date, today: { seconds, hours, apps }, week };
};
samples.widget_rates = () => P.has("norates") ? null : { date: "2026-12-22", before: "2026-12-21", rates: { USD: 1.1712, GBP: .8741, INR: 105.42, JPY: 183.9, AED: 4.301, AUD: 1.77, CHF: .931, CAD: 1.612, SGD: 1.514, CNY: 8.24 }, old: { USD: 1.1698, GBP: .8755, INR: 105.11, JPY: 184.6, AUD: 1.768, CHF: .931, CAD: 1.615, SGD: 1.512, CNY: 8.25 } };
samples.widget_calendar = ({ source }) => { if (P.has("nocalendar")) throw "This calendar cannot be reached."; return { at: Math.floor(Date.now() / 1000), text: window.__ics ?? "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n", source }; };
{ const list = samples.folder_list, t = Math.floor(Date.now() / 1000), F = "C:\\Users\\me\\Documents\\";
  const recent = [["Lease draft v4.pdf", "pdf", "PDF document", 900], ["Site photos", "folder", "Folder", 4000], ["Budget 2027.xlsx", "sheet", "Excel workbook", 9000], ["IMG_2041.jpg", "image", "JPEG image", 20000], ["Meeting with the surveyor and the architect, long name.docx", "text", "Word document", 90000], ["plan.dwg", "other", "DWG file", 100000], ["Song.mp3", "audio", "MP3 audio", 200000], ["Clip.mp4", "video", "MPEG-4 movie", 300000]]
    .map(([name, kind, type_name, ago]) => ({ path: F + name, name, kind, type_name, is_dir: kind === "folder", size: 48000, modified: t - ago, created: t - ago, hidden: false, link: false }));
  samples.folder_list = (a) => a.path === "mac_into_pc:recents" || !list ? { path: a.path, name: a.path === "mac_into_pc:recents" ? "Recents" : a.path.split("\\").pop(), items: P.has("nofiles") ? [] : recent } : list(a); }

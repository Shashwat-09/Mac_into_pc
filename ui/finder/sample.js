// Sample answers for the Finder without Tauri: a small disk in memory that can be changed. Nothing here runs in the real app.
// Address switches: ?path=C:\... (start folder) ?slow (each folder takes 1.5 s, or ?slow=ms) ?denied ?gone ?offline ?empty (the start folder) ?nofolders ?notags
// For scripts: window.__calls = [[command, args]], window.__delay = (command, args) => ms, window.__fail = (command, args) => "Sentence."
import { samples, emitMock } from "../bridge.js";

const P = new URLSearchParams(location.search);
const now = Math.floor(Date.now() / 1000), H = 3600, D = 86400;
export const HOME = "C:\\Users\\me";
const words = { image: ["jpg", "JPEG image"], video: ["mp4", "MPEG-4 movie"], pdf: ["pdf", "PDF document"], audio: ["m4a", "MPEG-4 audio"], text: ["txt", "Text document"], other: ["", "File"] };
const types = { png: "PNG image", heic: "HEIC image", mov: "QuickTime movie", mp3: "MP3 audio", csv: "CSV document", md: "Markdown document", docx: "Microsoft Word document", xlsx: "Microsoft Excel worksheet", pptx: "Microsoft PowerPoint presentation", zip: "Compressed folder", exe: "Application", lnk: "Shortcut", dwg: "AutoCAD drawing", skp: "SketchUp model", ini: "Configuration settings", json: "JSON file", js: "JavaScript file", css: "CSS file" };
const kinds = { jpg: "image", png: "image", heic: "image", mp4: "video", mov: "video", pdf: "pdf", m4a: "audio", mp3: "audio", txt: "text", csv: "text", md: "text", json: "text", js: "text", css: "text", ini: "text" };

const disk = new Map();   // folder path in lower case -> Entry[]
const key = (p) => p.replace(/\\+$/, "").toLowerCase();
const join = (dir, name) => dir.replace(/\\$/, "") + "\\" + name;
const cutLast = (p) => { const i = p.replace(/\\$/, "").lastIndexOf("\\"); return i < 0 ? null : i === 2 ? p.slice(0, 3) : p.slice(0, i); };
const last = (p) => p.replace(/\\$/, "").split("\\").pop();
const entry = (dir, name, size, ago, more = {}) => {
  const ext = name.includes(".") ? name.split(".").pop().toLowerCase() : "", kind = kinds[ext] ?? "other";
  return { path: join(dir, name), name: ext === "lnk" ? name.slice(0, -4) : name, kind, type_name: types[ext] ?? words[kind][1], is_dir: false, size, modified: now - ago, created: now - ago - 5 * D, hidden: false, online_only: false, ...more };
};
const folder = (dir, name, ago, more = {}) => ({ path: join(dir, name), name, kind: "folder", type_name: "Folder", is_dir: true, size: null, modified: now - ago, created: now - ago - 90 * D, hidden: false, online_only: false, ...more });
const put = (dir, items) => { disk.set(key(dir), items); for (const e of items) if (e.is_dir && !disk.has(key(e.path))) disk.set(key(e.path), []); };

const DL = HOME + "\\Downloads", DOC = HOME + "\\Documents", PIC = HOME + "\\Pictures", DESK = HOME + "\\Desktop", MOV = HOME + "\\Videos", MUS = HOME + "\\Music", CLOUD = HOME + "\\OneDrive";
put("C:\\", [folder("C:\\", "Program Files", 9 * D), folder("C:\\", "Users", 200 * D), folder("C:\\", "Windows", 3 * D)]);
put("D:\\", [folder("D:\\", "Backups", 12 * D), folder("D:\\", "Film projects", 40 * D), entry("D:\\", "Archive 2024.zip", 8812004211, 380 * D)]);
put("E:\\", [entry("E:\\", "Slides for Sam.pptx", 5120331, 2 * D), folder("E:\\", "Photos", 6 * D)]);
put("C:\\Users\\Public", [folder("C:\\Users\\Public", "Public Documents", 40 * D), folder("C:\\Users\\Public", "Public Pictures", 60 * D), entry("C:\\Users\\Public", "House rules.pdf", 81204, 12 * D)]);
put("C:\\Users", [folder("C:\\Users", "me", 2 * H), folder("C:\\Users", "Public", 300 * D)]);
put(HOME, [folder(HOME, "Desktop", 2 * H), folder(HOME, "Documents", 5 * H), folder(HOME, "Downloads", 300), folder(HOME, "Music", 30 * D), folder(HOME, "OneDrive", D), folder(HOME, "Pictures", 4 * H), folder(HOME, "Videos", 8 * D)]);
// 40 of everything
put(DL, [
  folder(DL, "Drawings", 2 * H), folder(DL, "Holiday in Kutch", 3 * D), folder(DL, "Invoices", 6 * D), folder(DL, "Fonts", 44 * D), folder(DL, "Old downloads", 210 * D), folder(DL, "Website", 26 * H), folder(DL, "A folder with a very long name that will not fit on two lines", 70 * D), folder(DL, "Empty", 9 * D),
  entry(DL, "IMG_2041.jpg", 3811204, 4000), entry(DL, "IMG_2042.jpg", 4120877, 4100), entry(DL, "Evening at the bay.jpg", 6291456, 27 * H), entry(DL, "Dunes, first light.jpg", 5012341, 3 * D), entry(DL, "Terrace portrait.jpg", 2911204, 5 * D), entry(DL, "Screenshot 2026-12-20 at 18.04.22 of the whole site plan with notes.png", 1204331, 3 * D), entry(DL, "Logo, final.png", 88120, 18 * D), entry(DL, "Garden.heic", 1811204, 33 * D, { online_only: true }),
  entry(DL, "walkthrough.mp4", 91220411, 6 * H), entry(DL, "Drone over the site.mov", 412204110, 8 * D), entry(DL, "Birthday.mp4", 182204110, 61 * D),
  entry(DL, "Lease draft v4.pdf", 482113, 300), entry(DL, "Invoice 0117.pdf", 99120, 2 * D), entry(DL, "Tender documents, volume 2, structural.pdf", 18204113, 14 * D), entry(DL, "Boarding pass.pdf", 210113, 95 * D), entry(DL, "Manual.pdf", 7204113, 400 * D),
  entry(DL, "Interview take 2.m4a", 7120331, 28 * H), entry(DL, "Night Drive.mp3", 9120331, 50 * D),
  entry(DL, "prices.csv", 20411, D + 2 * H), entry(DL, "read me first.txt", 1204, 11 * D), entry(DL, "notes.md", 4204, 5 * H), entry(DL, "settings.json", 912, 21 * D),
  entry(DL, "Quarterly report.docx", 312204, 7 * H), entry(DL, "Budget 2027.xlsx", 88204, 4 * D), entry(DL, "Client presentation.pptx", 12204331, 9 * D),
  entry(DL, "Site plan, revision C.dwg", 2204331, 10 * H), entry(DL, "Pavilion.skp", 48204331, 16 * D), entry(DL, "Photos from Sam.zip", 221204331, 2 * D), entry(DL, "setup-tools.exe", 55220331, 20 * D), entry(DL, "Revit.lnk", 1204, 130 * D), entry(DL, "no ending", 0, 77 * D), entry(DL, "Zahnräder größer als 日本語.txt", 2048, 6 * D),
  entry(DL, ".hidden-settings.ini", 312, 80 * D, { hidden: true }), folder(DL, ".cache", 80 * D, { hidden: true }),
]);
put(DL + "\\Drawings", [folder(DL + "\\Drawings", "Ground floor", 4 * H), folder(DL + "\\Drawings", "First floor", 5 * H), folder(DL + "\\Drawings", "Details", 2 * D), entry(DL + "\\Drawings", "Overview.pdf", 2204113, 2 * H), entry(DL + "\\Drawings", "Section A.dwg", 1204113, 3 * H)]);
put(DL + "\\Drawings\\Ground floor", [folder(DL + "\\Drawings\\Ground floor", "Kitchen", 8 * H), entry(DL + "\\Drawings\\Ground floor", "Plan.dwg", 3204113, 4 * H), entry(DL + "\\Drawings\\Ground floor", "Plan.pdf", 904113, 4 * H)]);
put(DL + "\\Drawings\\Ground floor\\Kitchen", [entry(DL + "\\Drawings\\Ground floor\\Kitchen", "Cabinets.jpg", 2904113, 8 * H), entry(DL + "\\Drawings\\Ground floor\\Kitchen", "Cabinets.dwg", 804113, 9 * H)]);
put(DL + "\\Holiday in Kutch", Array.from({ length: 14 }, (_, i) => entry(DL + "\\Holiday in Kutch", `DSC_0${410 + i * 3}.jpg`, 4e6 + i * 311777, 3 * D + i * 900)));
put(DL + "\\Invoices", Array.from({ length: 9 }, (_, i) => entry(DL + "\\Invoices", `Invoice 01${18 + i}.pdf`, 91000 + i * 4111, (6 + i * 11) * D)));
put(DL + "\\Website", [folder(DL + "\\Website", "images", 2 * D), entry(DL + "\\Website", "main.js", 9120, 26 * H), entry(DL + "\\Website", "main.css", 4120, 27 * H)]);
put(DOC, [folder(DOC, "Contracts", 3 * D), folder(DOC, "Letters", 40 * D), folder(DOC, "Taxes", 100 * D), entry(DOC, "Letter to the bank.docx", 41204, 2 * D), entry(DOC, "Plan for the year.xlsx", 81204, 5 * H), entry(DOC, "Ideas.txt", 2204, 6 * H)]);
put(DOC + "\\Contracts", [entry(DOC + "\\Contracts", "Lease.pdf", 382113, 3 * D), entry(DOC + "\\Contracts", "Work agreement.docx", 62113, 30 * D)]);
put(PIC, [folder(PIC, "Screenshots", 4 * H), folder(PIC, "Wallpapers", 60 * D), ...["Harbour", "Roof garden", "Old town", "Salt desert", "Workshop", "River in the morning"].map((n, i) => entry(PIC, n + ".jpg", 3e6 + i * 411777, 4 * H + i * 2 * D))]);
put(PIC + "\\Screenshots", [1, 2, 3].map((n) => entry(PIC + "\\Screenshots", `Screenshot ${n}.png`, 812000 + n * 4000, n * 4 * H)));
put(DESK, [folder(DESK, "Current project", 2 * H), entry(DESK, "To do.txt", 412, 2 * H), entry(DESK, "Sketch.png", 912041, D), entry(DESK, "Chrome.lnk", 1204, 200 * D)]);
put(MOV, [entry(MOV, "Site timelapse.mp4", 912204110, 8 * D), entry(MOV, "Concert.mov", 612204110, 90 * D)]);
put(MUS, [folder(MUS, "The Long Weekend", 30 * D), entry(MUS, "Demo.m4a", 5204110, 31 * D)]);
put(CLOUD, [folder(CLOUD, "Shared with Sam", D), entry(CLOUD, "Insurance.pdf", 182113, 20 * D, { online_only: true }), entry(CLOUD, "Passport.jpg", 1182113, 400 * D, { online_only: true })]);
// As the engine tells it: the real path in the bin, and the name it had.
const BIN = "C:\\$Recycle.Bin\\S-1-5-21-1001";
const bin = [entry(BIN, "$RA1B2C3.pdf", 382113, 9 * D, { name: "Old lease.pdf", from: DOC }), entry(BIN, "$RD4E5F6.jpg", 2382113, 3 * D, { name: "Blurry.jpg", from: PIC }), folder(BIN, "$RG7H8I9", 12 * D, { name: "Drafts", from: DOC })];
const apps = ["Calculator", "Calendar", "Camera", "Chrome", "Excel", "Mail", "Maps", "Notepad", "Paint", "Photos", "PowerPoint", "Revit", "SketchUp", "Spotify", "Terminal", "Word"].map((name) => ({ path: `shell:AppsFolder\\Sample.${name}!App`, name, kind: "other", type_name: "Application", is_dir: false, size: null, modified: 0, created: 0, hidden: false, online_only: false }));

const START = P.get("path") ?? DL;
if (P.has("empty")) disk.set(key(START), []);
if (P.has("nofolders")) disk.set(key(START), disk.get(key(START)).filter((e) => !e.is_dir));
const drives = () => [["C:\\", "Windows (C:)", "drive", false, 184e9, 512e9], ["D:\\", "Work (D:)", "drive", false, 611e9, 1000e9], ["E:\\", "SAM USB (E:)", "usb", true, 11e9, 32e9]].filter(([p]) => !gone.has(p)).map(([path, name, sign, eject, free, total]) => ({ name, path, sign, eject, free, total }));
const gone = new Set();
const place = (name, path, sign) => ({ name, path, sign, eject: false, free: null, total: null });
const places = () => ({
  favourites: [place("Recents", "mac_into_pc:recents", "recents"), place("Applications", "mac_into_pc:apps", "apps"), place("Desktop", DESK, "desktop"), place("Documents", DOC, "documents"), place("Downloads", DL, "downloads"), place("Pictures", PIC, "pictures"), place("Music", MUS, "music"), place("Movies", MOV, "videos"), place("me", HOME, "home")],
  cloud: [place("OneDrive", CLOUD, "cloud")],
  drives: [...drives(), place("This PC", "mac_into_pc:computer", "computer")],
});
const all = () => [...disk.values()].flat();
const TAGS = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"];
const tags = new Map(P.has("notags") ? [] : [[DL + "\\Boarding pass.pdf", ["Blue"]], [DL + "\\Drawings", ["Green"]], [DL + "\\IMG_2041.jpg", ["Red", "Yellow"]], [DL + "\\Lease draft v4.pdf", ["Orange"]], [DOC + "\\Contracts", ["Purple"]], [HOME + "\\Documents", ["Green"]], [PIC + "\\Harbour.jpg", ["Blue"]]]);
const tagList = () => ({ colors: TAGS, of: Object.fromEntries(tags) });
const tagTold = () => emitMock("tags-changed", tagList());
const clone = (v) => structuredClone(v);

function list({ path, hidden }) {
  const start = key(path) === key(START);
  if (start && P.has("denied")) throw "You do not have access to this folder.";
  if (start && P.has("gone")) throw "This folder is not there any more.";
  if (start && P.has("offline")) throw "This drive is not connected.";
  const base = { parent: null, more: false, free: 184203411456, writable: true, crumbs: [] };
  if (path === "mac_into_pc:recents") return { ...base, path, name: "Recents", crumbs: [{ name: "Recents", path }], items: clone(all().filter((e) => !e.is_dir && !e.hidden).sort((a, b) => b.modified - a.modified).slice(0, 24)), writable: false, free: null };
  if (path === "mac_into_pc:trash") return { ...base, path, name: "Trash", crumbs: [{ name: "Trash", path }], items: clone(bin), writable: false, free: null };
  if (path === "mac_into_pc:apps") return { ...base, path, name: "Applications", crumbs: [{ name: "Applications", path }], items: clone(apps), writable: false, free: null };
  if (path === "mac_into_pc:computer") return { ...base, path, name: "This PC", crumbs: [{ name: "This PC", path }], items: drives().map((d) => ({ ...folder("", "", 0), modified: 0, created: 0, path: d.path, name: d.name, type_name: d.sign === "usb" ? "Removable drive" : "Drive" })), writable: false, free: null };
  if (path === "mac_into_pc:shared") return { ...base, path, name: "Shared", crumbs: [{ name: "Shared", path }], items: clone(disk.get(key("C:\\Users\\Public"))) };
  if (path.startsWith("mac_into_pc:tag:")) { const name = path.slice("mac_into_pc:tag:".length); return { ...base, path, name, crumbs: [{ name, path }], items: clone(all().filter((e) => tags.get(e.path)?.includes(name))), writable: false, free: null }; }
  if (path.startsWith("mac_into_pc:")) throw "There is no such folder.";
  const items = disk.get(key(path));
  if (!items) throw "This folder is not there any more.";
  const crumbs = []; let at = path.length > 3 ? path.replace(/\\$/, "") : path;
  for (let p = at; p; p = p.length > 3 ? cutLast(p) : null) crumbs.unshift({ name: p.length > 3 ? last(p) : drives().find((d) => d.path === p)?.name ?? p, path: p });
  return { ...base, path: at, name: crumbs.at(-1).name, crumbs, parent: at.length > 3 ? cutLast(at) : "mac_into_pc:computer", items: clone(items.filter((e) => hidden || !e.hidden)) };
}

const free = (dir, name) => {
  const names = new Set((disk.get(key(dir)) ?? []).map((e) => last(e.path).toLowerCase())); if (!names.has(name.toLowerCase())) return name;
  const dot = name.lastIndexOf("."), [stem, ext] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  for (let n = 2; ; n++) if (!names.has(`${stem} ${n}${ext}`.toLowerCase())) return `${stem} ${n}${ext}`;
};
const take = (path) => { const l = disk.get(key(cutLast(path) ?? "")), i = l?.findIndex((e) => key(e.path) === key(path)) ?? -1; if (i < 0) throw "This item is not there any more."; return l.splice(i, 1)[0]; };
const look = (path) => all().find((e) => key(e.path) === key(path));
const add = (dir, e, name = last(e.path)) => {
  const old = e.path, to = join(dir, free(dir, name)); const fresh = { ...e, path: to, name: e.type_name === "Shortcut" ? last(to).replace(/\.lnk$/, "") : last(to) };
  if (e.is_dir) disk.set(key(to), (disk.get(key(old)) ?? []).map((x) => ({ ...x, path: join(to, last(x.path)) })));
  if (tags.has(old) && !look(old)) { tags.set(to, tags.get(old)); tags.delete(old); setTimeout(tagTold); }   // moved or renamed
  disk.get(key(dir))?.push(fresh); return to;
};
let clip = null, undo = null;
const acts = {
  "open": () => [], "properties": () => [], "terminal": () => [], "open-with": () => [],
  "copy": (a) => a.paths.map((p) => add(a.to, look(p))),
  "move": (a) => { const from = a.paths.map(cutLast), made = a.paths.map((p) => { const e = take(p); return add(a.to, e); }); undo = () => made.map((p, i) => add(from[i], take(p))); return made; },
  "drop": (a) => acts[a.name || (a.paths[0].slice(0, 2).toLowerCase() === a.to.slice(0, 2).toLowerCase() ? "move" : "copy")](a),
  "trash": (a) => { const e = a.paths.map(take), dirs = a.paths.map(cutLast); bin.push(...e.map((x, i) => ({ ...x, path: join(BIN, `$R${100000 + bin.length + i}`), name: x.name, was: x, from: dirs[i] }))); undo = () => e.map((x, i) => { bin.splice(bin.findIndex((b) => b.was === x), 1); return add(dirs[i], x); }); return []; },
  "rename": (a) => { if (/[\\/:*?"<>|]/.test(a.name)) throw "A name cannot hold any of these signs: \\ / : * ? \" < > |."; const dir = cutLast(a.paths[0]), old = last(a.paths[0]); if (old.toLowerCase() !== a.name.toLowerCase() && disk.get(key(dir)).some((x) => last(x.path).toLowerCase() === a.name.toLowerCase())) throw "There is an item with this name already."; const e = take(a.paths[0]), made = add(dir, e, a.name); undo = () => [add(dir, take(made), old)]; return [made]; },
  "new-folder": (a) => { const made = add(a.to, folder(a.to, "New Folder", 0), a.name ?? "New Folder"); undo = () => { take(made); return []; }; return [made]; },
  "duplicate": (a) => a.paths.map((p) => { const e = look(p), n = last(p), d = n.lastIndexOf("."); return add(cutLast(p), e, d > 0 && !e.is_dir ? `${n.slice(0, d)} copy${n.slice(d)}` : `${n} copy`); }),
  "clip-copy": (a) => { clip = { what: "copy", paths: a.paths }; return []; }, "clip-cut": (a) => { clip = { what: "move", paths: a.paths }; return []; },
  "clip-paste": (a) => { if (!clip) throw "There are no files to paste."; const r = acts[clip.what]({ paths: clip.paths, to: a.to }); if (clip.what === "move") clip = null; return r; },
  "undo": () => { if (!undo) throw "There is nothing to undo."; const f = undo; undo = null; return f(); },
  "compress": (a) => [add(cutLast(a.paths[0]), entry(cutLast(a.paths[0]), "x.zip", 120411, 0), a.paths.length > 1 ? "Archive.zip" : last(a.paths[0]) + ".zip")],
  "shortcut": (a) => a.paths.map((p) => add(cutLast(p), entry(cutLast(p), "x.lnk", 1204, 0), last(p) + " - Shortcut.lnk")),
  "put-back": (a) => a.paths.map((p) => { const i = bin.findIndex((e) => e.path === p); if (i < 0) throw "Windows does not know where this came from."; const [{ was, from, ...e }] = bin.splice(i, 1); return add(from, was ?? e, was ? undefined : e.name); }),
  "empty-trash": () => { if (!bin.length) throw "The Trash is empty already."; bin.length = 0; return []; },
  "eject": (a) => { a.paths.forEach((p) => gone.add(p)); return []; },
};

const answers = {
  finder_start: () => ({ path: START, select: P.get("select") }),
  finder_open: () => null, finder_window: () => null, folder_watch: () => null, file_drag: () => "none", quicklook: () => null, open_window: () => null, small_open: () => null, launch: () => null,
  tags_get: tagList, tags_set: ({ paths, tags: names }) => { for (const p of paths) names.length ? tags.set(p, names) : tags.delete(p); tagTold(); return tagList(); },
  folder_list: list, folder_places: places,
  folder_find: ({ path, q }) => { if (!q.trim()) return []; if (path.startsWith("mac_into_pc:")) return list({ path }).items.filter((e) => e.name.toLowerCase().includes(q.toLowerCase())); const under = key(path) + "\\", t = q.toLowerCase(); return clone(all().filter((e) => key(e.path).startsWith(under) && !e.hidden && e.name.toLowerCase().includes(t)).sort((a, b) => b.modified - a.modified).slice(0, 200)); },
  file_info: ({ path }) => {
    if (/^(mac_into_pc|shell):/.test(path)) throw "There is nothing more to say about this.";
    const e = look(path) ?? bin.find((x) => x.path === path) ?? { ...folder("", "", 30 * D), path, name: drives().find((d) => d.path === path)?.name ?? last(path) }, inside = e.is_dir ? all().filter((x) => key(x.path).startsWith(key(path) + "\\")) : [];
    const size = e.is_dir ? inside.reduce((n, x) => n + (x.size ?? 0), 0) : e.size, wide = e.kind === "image" || e.kind === "video";
    return { path: e.path, name: e.name, type_name: e.type_name, is_dir: e.is_dir, size, size_on_disk: Math.ceil(size / 4096) * 4096, files: inside.filter((x) => !x.is_dir).length, folders: inside.filter((x) => x.is_dir).length, partly: e.is_dir && P.has("partly"), created: e.created, modified: e.modified, opened: now - 600, read_only: false, hidden: e.hidden, opens_with: e.is_dir ? null : { image: "Photos", video: "Media Player", audio: "Media Player", pdf: "Chrome", text: "Notepad" }[e.kind] ?? "Word", width: wide ? 4032 : null, height: wide ? 3024 : null };
  },
  file_do: (a) => acts[a.what](a.to === "mac_into_pc:shared" ? { ...a, to: "C:\\Users\\Public" } : a) ?? [],
};
for (const [name, answer] of Object.entries(answers)) samples[name] = async (args) => {
  (window.__calls ??= []).push([name, clone(args)]);
  const wait = window.__delay?.(name, args) ?? (P.has("slow") && (name === "folder_list" || name === "folder_find") ? +(P.get("slow") || 1500) : 0);
  if (wait) await new Promise((r) => setTimeout(r, wait));
  const no = window.__fail?.(name, args); if (no) throw no;
  return answer(args);
};

// ---------- pictures ----------
const svg = (w, h, body) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${body}</svg>`);
const hash = (s) => [...s].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
const skies = [["#f7c59f", "#e07a5f", "#3d405b", "#81503f"], ["#bfe3f5", "#7fb7d9", "#2f6d5b", "#1f4d40"], ["#fde2b8", "#f4a259", "#8c5a3c", "#5b3a29"], ["#27315e", "#7a5ea8", "#1c2340", "#10152b"], ["#cfe8dc", "#8fc1a9", "#4f7f63", "#2f5641"], ["#ffd9d0", "#e5989b", "#6d6875", "#444056"], ["#d7ecff", "#9cc5ec", "#c7a26b", "#8f6e43"]];
/** What a photo, film or PDF shows, in its own shape. Other files: null. */
export function samplePicture(e) {
  const n = hash(e.path), [a, b, c, d] = skies[n % skies.length];
  if (e.kind === "image" || e.kind === "video") {
    const tall = e.kind === "image" && n % 4 === 0, [w, h] = e.kind === "video" ? [320, 180] : tall ? [210, 280] : [320, 240], x = 40 + n % (w - 80), y = h * (.22 + n % 7 / 30);
    return svg(w, h, `<defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="${b}"/><stop offset=".75" stop-color="${a}"/></linearGradient></defs><rect width="${w}" height="${h}" fill="url(#g)"/><circle cx="${x}" cy="${y}" r="${h / 11}" fill="#fff" opacity=".85"/><path d="M0 ${h * .62}Q${w * .25} ${h * .4} ${w * .5} ${h * .6}T${w} ${h * .52}V${h}H0Z" fill="${c}" opacity=".75"/><path d="M0 ${h * .8}Q${w * .3} ${h * .58} ${w * .62} ${h * .8}T${w} ${h * .7}V${h}H0Z" fill="${d}"/>`);
  }
  if (e.kind === "pdf") return svg(210, 297, `<rect width="210" height="297" fill="#fff"/><rect x="24" y="26" width="${80 + n % 60}" height="12" rx="2" fill="#33363d"/>` + Array.from({ length: 17 }, (_, i) => `<rect x="24" y="${56 + i * 12}" width="${i % 6 === 5 ? 70 : 150 + (n >> i) % 12}" height="4" rx="2" fill="#b9bcc4"/>`).join(""));
  return null;
}
/** The icon of a file: a white page with a folded corner and the ending on it. */
export function sampleIcon(e) {
  const ext = (last(e.path).split(".")[1] ? last(e.path).split(".").pop() : "").slice(0, 4), col = { docx: "#2b67c5", xlsx: "#1f8a4c", pptx: "#d2562b", zip: "#8e8e93", exe: "#5a5f73", dwg: "#b3261e", skp: "#1f7fae", csv: "#1f8a4c", mp3: "#e0457b", m4a: "#e0457b" }[ext.toLowerCase()] ?? "#6b6f7a";
  return svg(128, 128, `<defs><linearGradient id="p" x2="0" y2="1"><stop stop-color="#fff"/><stop offset="1" stop-color="#ececf0"/></linearGradient></defs><path d="M31 6h44l24 24v86a6 6 0 0 1-6 6H31a6 6 0 0 1-6-6V12a6 6 0 0 1 6-6z" fill="url(#p)" stroke="#0002"/><path d="M75 6l24 24H81a6 6 0 0 1-6-6z" fill="#d5d6dc"/><text x="62" y="100" font-family="Segoe UI" font-size="21" font-weight="700" fill="${col}" text-anchor="middle">${ext.toUpperCase()}</text>`);
}

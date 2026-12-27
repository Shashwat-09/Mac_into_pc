// Sample answers for the desktop without Tauri: two folders in memory. Nothing here runs in the real app.
// Address switches: ?wall=bright|dark|busy ?n=200 (so many files) ?denied (the shared desktop cannot be read) ?away (not in front) ?spots (places from before)
//   ?noicons (Windows shows none) ?widgetsoff (the setting is off) ?system (all icons of Windows) ?hidden (hidden files show) ?slow=ms and ?locked=n (the own desktop answers late, or refuses n times)
// For scripts: window.__calls = [[command, args]], window.__fail = (what, args) => "Sentence.", window.__delay = (what, args) => ms
import { samples, emitMock, call } from "../bridge.js";
import { sampleIcon, samplePicture } from "../finder/sample.js";
export { sampleIcon, samplePicture };

const P = new URLSearchParams(location.search), now = Math.floor(Date.now() / 1000), D = 86400;
const MINE = "C:\\Users\\me\\Desktop", ALL = "C:\\Users\\Public\\Desktop";
const words = { jpg: ["image", "JPEG image"], png: ["image", "PNG image"], mp4: ["video", "MPEG-4 movie"], pdf: ["pdf", "PDF document"], m4a: ["audio", "MPEG-4 audio"], txt: ["text", "Text document"], docx: ["other", "Microsoft Word document"], xlsx: ["other", "Microsoft Excel worksheet"], zip: ["other", "ZIP archive"], skp: ["other", "SketchUp model"], lnk: ["other", "Shortcut"], ini: ["text", "Settings"] };
const last = (p) => p.split("\\").pop(), dirOf = (p) => p.slice(0, p.lastIndexOf("\\"));
const file = (dir, name, size, ago) => { const [kind, type_name] = words[name.split(".").pop()] ?? ["other", "File"]; return { path: `${dir}\\${name}`, name: name.replace(/\.lnk$/, ""), kind, type_name, is_dir: false, size, modified: now - ago, created: now - ago - 5 * D, hidden: name === "desktop.ini", online_only: false }; };
const dirs = (dir, name, ago) => ({ path: `${dir}\\${name}`, name, kind: "folder", type_name: "Folder", is_dir: true, size: null, modified: now - ago, created: now - ago - 90 * D, hidden: false, online_only: false });
const disk = {
  [MINE]: [dirs(MINE, "Current project", 7200), dirs(MINE, "Site photos", 3 * D), file(MINE, "Lease draft v4.pdf", 482113, 300), file(MINE, "IMG_2041.jpg", 3811204, 4000), file(MINE, "Evening at the bay.jpg", 6291456, 27 * 3600), file(MINE, "Quarterly report.docx", 312204, 25200), file(MINE, "Budget 2027.xlsx", 88204, 4 * D), file(MINE, "walkthrough.mp4", 91220411, 6 * 3600), file(MINE, "To do.txt", 412, 7200), file(MINE, "Interview take 2.m4a", 7120331, 28 * 3600), file(MINE, "Tender documents, volume 2, structural.pdf", 18204113, 14 * D), file(MINE, "Pavilion.skp", 48204331, 16 * D), file(MINE, "Photos from Sam.zip", 221204331, 2 * D), file(MINE, "desktop.ini", 282, 300 * D)],
  [ALL]: [file(ALL, "Chrome.lnk", 1204, 130 * D), file(ALL, "desktop.ini", 174, 300 * D)],
};
if (P.has("hidden")) disk[MINE].push({ ...file(MINE, "Old notes.txt", 900, 9 * D), hidden: true }, { ...file(MINE, "swap.sys", 900, 9 * D), hidden: true });
let locked = +(P.get("locked") ?? 0);
const system = P.has("system") ? [["computer", "mac_into_pc:computer", "This PC"], ["home", "C:\\Users\\me", "me"], ["network", "mac_into_pc:network", "Network"], ["trash", "mac_into_pc:trash", "Trash"]].map(([kind, path, name]) => ({ kind, path, name })) : [];
if (P.has("n")) disk[MINE] = Array.from({ length: +P.get("n") }, (_, i) => i % 9 ? file(MINE, `Photo ${i + 1}.jpg`, 3e6 + i, i * 900) : dirs(MINE, `Folder ${i + 1}`, i * 900));
const free = (dir, name) => { const has = (n) => disk[dir].some((e) => last(e.path).toLowerCase() === n.toLowerCase()), d = name.lastIndexOf("."), [a, b] = d > 0 ? [name.slice(0, d), name.slice(d)] : [name, ""]; if (!has(name)) return name; for (let n = 2; ; n++) if (!has(`${a} ${n}${b}`)) return `${a} ${n}${b}`; };
const take = (p) => { const l = disk[dirOf(p)], i = l?.findIndex((e) => e.path === p) ?? -1; if (i < 0) throw "This item is not there any more."; return l.splice(i, 1)[0]; };
const add = (dir, e, name) => { const n = free(dir, name), fresh = { ...e, path: `${dir}\\${n}`, name: n.replace(/\.lnk$/, "") }; disk[dir]?.push(fresh); return fresh.path; };
let undo = null, clip = [];
const acts = {
  "open": () => [], "properties": () => [], "open-with": () => [], "clip-cut": () => [], "clip-copy": (a) => { clip = a.paths; return []; },
  "trash": (a) => { const gone = a.paths.map(take); undo = () => gone.map((e) => { disk[dirOf(e.path)].push(e); return e.path; }); return []; },
  "undo": () => { if (!undo) throw "There is nothing to undo."; const f = undo; undo = null; return f(); },
  "rename-whole": (a) => { const e = take(a.paths[0]); return [add(dirOf(e.path), e, a.name)]; },
  "new-folder": (a) => [add(a.to, dirs(a.to, "New Folder", 0), "New Folder")],
  "duplicate": (a) => a.paths.map((p) => { const e = disk[dirOf(p)].find((x) => x.path === p), n = last(p), d = n.lastIndexOf("."); return add(dirOf(p), e, d > 0 ? `${n.slice(0, d)} copy${n.slice(d)}` : `${n} copy`); }),
  "compress": (a) => [add(MINE, file(MINE, "x.zip", 120411, 0), a.paths.length > 1 ? "Archive.zip" : last(a.paths[0]) + ".zip")],
  "shortcut": (a) => a.paths.map((p) => add(MINE, file(MINE, "x.lnk", 1204, 0), last(p) + " - Shortcut.lnk")),
  "drop": (a) => a.paths.map((p) => { const e = disk[dirOf(p)] ? take(p) : file(dirOf(p), last(p), 1000, 0); return disk[a.to] ? add(a.to, e, last(p)) : `${a.to}\\${last(p)}`; }),
  "clip-paste": (a) => clip.map((p) => add(a.to, disk[dirOf(p)]?.find((x) => x.path === p) ?? file(a.to, last(p), 1000, 0), last(p))),
};
const changed = (dir) => setTimeout(() => emitMock("folder-changed", { path: dir }), 30);
const from = P.has("spots") ? [["Lease draft v4.pdf", 0, 5], ["IMG_2041.jpg", 40, 2], ["To do.txt", 3, 0]].map(([n, col, row]) => ({ path: `${MINE}\\${n}`, col, row })) : [];
const tones = { Red: 1, Orange: 1, Yellow: 1, Green: 1, Blue: 1, Purple: 1, Gray: 1 }, tags = new Map([[`${MINE}\\IMG_2041.jpg`, ["Blue"]], [`${MINE}\\Quarterly report.docx`, ["Red", "Green"]]]);
const answers = {
  desktop_state: () => ({ folders: [MINE, ALL], system, hidden: P.has("hidden"), icons: !P.has("noicons"), spots: from, sort: P.get("sort") ?? "none", icon: +(P.get("icon") ?? 64), top: 34, bottom: 82 }), desktop_save: () => null,
  folder_list: ({ path, hidden }) => { if (path === MINE && locked-- > 0) throw "You do not have access to this folder."; if (path === ALL && P.has("denied")) throw "You do not have access to this folder."; return { path, name: "Desktop", crumbs: [], parent: null, items: structuredClone(disk[path].filter((e) => hidden || !e.hidden)), more: false, free: 184e9, writable: true }; },
  finder_open: () => null, quicklook: () => null, launch: () => null, small_open: () => null,
  tags_get: () => ({ colors: Object.keys(tones), of: Object.fromEntries(tags) }), tags_set: ({ paths, tags: names }) => { for (const p of paths) names.length ? tags.set(p, names) : tags.delete(p); const all = answers.tags_get(); emitMock("tags-changed", all); return all; },
  file_info: ({ path }) => { const e = [...disk[MINE], ...disk[ALL]].find((x) => x.path === path) ?? dirs(dirOf(path), last(path), 7200); return { path, name: e.name, type_name: e.type_name, is_dir: e.is_dir, size: e.size ?? 48211204, size_on_disk: e.size ?? 48300032, files: e.is_dir ? 12 : 0, folders: e.is_dir ? 2 : 0, partly: false, created: e.created, modified: e.modified, opened: now - 600, read_only: false, hidden: false, opens_with: e.is_dir ? null : "Preview", width: null, height: null }; },
  desktop_menu: ({ what }) => {
    const [, word, text] = /^(\S+) ?(.*)$/.exec(what); if (!text) return null;
    const a = JSON.parse(text), made = word === "do" ? acts[a.what](a) : word === "faint" ? a.paths.filter((p) => !p.endsWith(".sys")) : ["none"]; emitMock("desktop-did", { id: a.id, made }); if (word === "do") { changed(MINE); changed(ALL); } return null;
  },
};
for (const [name, answer] of Object.entries(answers)) samples[name] = async (args) => {
  const [, word, text] = name === "desktop_menu" ? /^(\S+) ?(.*)$/.exec(args.what) : [], a = text ? JSON.parse(text) : args, what = text ? word === "do" ? a.what : word : word ?? name;
  (window.__calls ??= []).push([what, structuredClone(a)]);
  const wait = window.__delay?.(what, a) ?? (what === "folder_list" && a.path === MINE ? +(P.get("slow") ?? 0) : 0); if (wait) await new Promise((r) => setTimeout(r, wait));
  const no = window.__fail?.(what, a); if (no !== undefined) throw no;
  return answer(args);
};

// ---------- wallpapers ----------
const hash = (n) => { n = Math.imul(n ^ n >>> 15, 0x2c1b3c6d); n = Math.imul(n ^ n >>> 12, 0x297a2d39); return ((n ^ n >>> 15) >>> 0) / 2 ** 32; };
const WALLS = {
  bright: '<defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="#eaf3fb"/><stop offset=".6" stop-color="#ffffff"/><stop offset="1" stop-color="#f3ede4"/></linearGradient></defs><rect width="1600" height="1000" fill="url(#a)"/><path d="M0 760Q400 640 800 720T1600 660V1000H0z" fill="#fbfaf7"/><path d="M0 860Q500 760 1000 840T1600 800V1000H0z" fill="#efe8dc"/>',
  dark: '<defs><linearGradient id="a" x2=".3" y2="1"><stop stop-color="#0c1230"/><stop offset=".6" stop-color="#1d1f4a"/><stop offset="1" stop-color="#3a1f4d"/></linearGradient></defs><rect width="1600" height="1000" fill="url(#a)"/><path d="M0 720Q400 560 800 680T1600 600V1000H0z" fill="#0d1026"/>',
  busy: '<rect width="1600" height="1000" fill="#7fa6b8"/>' + Array.from({ length: 900 }, (_, i) => { const x = hash(i * 7 + 1) * 1640 - 20, y = hash(i * 7 + 2) * 1040 - 20, r = 14 + hash(i * 7 + 3) * 46, c = ["#fff7e6", "#f2c94c", "#2f5d3a", "#e2574c", "#ffffff", "#1f3a4d", "#8fc1a9", "#f6a6b2", "#30343b"][i % 9], t = hash(i * 7 + 4) * 360; return `<path d="M${-r} 0Q0 ${-r * .7} ${r} 0Q0 ${r * .7} ${-r} 0z" fill="${c}" transform="translate(${x.toFixed()} ${y.toFixed()})rotate(${t.toFixed()})"/>`; }).join(""),
};
const wall = WALLS[P.get("wall")] ?? null, svg = (body) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1000" viewBox="0 0 1600 1000" preserveAspectRatio="xMidYMid slice">${body}</svg>`);
if (wall) { document.documentElement.style.background = `url("${svg(wall)}") center / cover`; }
if (P.has("widgetsoff")) await call("set_settings", { patch: { widgets: false } });
/** The wallpaper as it is, for the time of editing. */
export const sharp = wall ? svg(wall) : null;
/** Stands for the blurred copy that Mac_into_pc keeps. */
export const paper = wall ? svg(`<filter id="soft" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="28"/></filter><g filter="url(#soft)">${wall}</g>`) : null;

// Sample answers for Get Info, copying and replacing without the app. Nothing here runs in Mac_into_pc itself.
// Get Info: ?item=pdf|photo|folder|drive|many (?n=3)|app|long|gone, ?locked, ?tagged, ?binned (it lies in the bin). Copying: ?count=3 ?part=.4 ?start ?stops ?runs (it goes on by itself).
// Replacing: ?more ?folders ?moves ?newer ?older ?long. For scripts: window.__calls = [[command, args]], window.__fail = (command) => "Sentence."
import { emitMock, samples } from "../bridge.js";

const P = new URLSearchParams(location.search), has = (k) => P.has(k);
const svg = (body, w = 64, h = 64) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w * 4}" height="${h * 4}">${body}</svg>`);
const paper = (mark) => svg(`<defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="#f3f3f4"/><stop offset="1" stop-color="#f5f5f6"/></linearGradient></defs><path d="M12 4h27l13 13v41H12z" fill="url(#a)" stroke="#000" stroke-opacity=".2"/><path d="M39 4v13h13z" fill="#fdfdfd" stroke="#000" stroke-opacity=".12"/>${mark}`);
const lines = '<path d="M20 28h11v9H20z" fill="#9a9a9e"/><path d="M35 29h9M35 35h9M20 43h24M20 49h24" stroke="#a9a9ae" stroke-width="2"/>';
const folder = svg('<path d="M4 16c0-3 2-5 5-5h12c2 0 3 .5 4.500 2l2 1.500h27c3 0 5.500 2 5.500 5V50H4z" fill="#3f97dc"/><rect x="4" y="20" width="56" height="34" rx="5" fill="#7cc5f4"/>');
const scene = (w, h) => svg(`<defs><linearGradient id="s" x2="0" y2="1"><stop stop-color="#f3c98b"/><stop offset="1" stop-color="#d9775a"/></linearGradient></defs><path d="M0 0h${w}v${h}H0z" fill="url(#s)"/><circle cx="${w * .7}" cy="${h * .36}" r="${h * .13}" fill="#fff3d6"/><path d="M0 ${h * .7}l${w * .3}-${h * .25} ${w * .25} ${h * .2} ${w * .2}-${h * .12} ${w * .25} ${h * .17}v${h}H0z" fill="#5a3b57"/>`, w, h);
const plan = svg('<path d="M0 0h96v70H0z" fill="#fff"/><path d="M10 12h40v5H10zM10 21h28v3H10z" fill="#26364a"/><path d="M12 32h36v26H12zM12 44h20M32 32v26M32 50h16" fill="none" stroke="#3a78c9" stroke-width="1.600"/><path d="M56 32h30M56 37h30M56 42h24M56 50h30M56 55h18" stroke="#a7afba" stroke-width="1.700"/>', 96, 70);

const now = Math.floor(Date.now() / 1000), at = Date.UTC(2026, 6, 14, 13, 22) / 1000;
const kind = P.get("item") ?? "pdf", me = "C:\\Users\\Sam", doc = me + "\\Documents";
const base = { is_dir: false, is_drive: false, place: ["Local Disk (C:)", "Users", "Sam", "Documents"], created: at, modified: at, opened: now - 4000, read_only: has("locked"), hidden: false, may_mark: true, online_only: false, opens_with: "Reader", capacity: null, free: null, format: null,
  tags: has("tagged") ? ["Red", "Blue"] : [], note: "", app: "" };
const items = {
  pdf: { path: doc + "\\House and Garden.pdf", name: "House and Garden.pdf", type_name: "PDF document", kind: "pdf", size: 111631362, on_disk: 111632384 },
  long: { path: doc + "\\Minutes of the meeting about the new workshop building, second draft with remarks.docx", name: "Minutes of the meeting about the new workshop building, second draft with remarks.docx", type_name: "Microsoft Word document", kind: "other", size: 48211, on_disk: 49152, place: ["Local Disk (C:)", "Users", "Sam", "Documents", "Projects", "Workshop building at the river", "Meetings"] },
  photo: { path: me + "\\Pictures\\Evening.jpg", name: "Evening.jpg", type_name: "JPEG image", kind: "image", size: 3811204, on_disk: 3813376, place: ["Local Disk (C:)", "Users", "Sam", "Pictures"], modified: now - 3000, opens_with: "Photos" },
  folder: { path: me + "\\Projects", name: "Projects", type_name: "Folder", kind: "folder", is_dir: true, size: null, on_disk: null, place: ["Local Disk (C:)", "Users", "Sam"], opens_with: null, modified: now - 90000 },
  drive: { path: "C:\\", name: "Local Disk (C:)", type_name: "Drive", kind: "folder", is_dir: true, is_drive: true, size: 381204811776, on_disk: 381204811776, place: [], capacity: 511101108224, free: 129896296448, format: "NTFS", may_mark: false, opens_with: null },
  app: { path: "C:\\Apps\\setup-tools.exe", name: "setup-tools.exe", type_name: "Application", kind: "other", size: 30411776, on_disk: 30412800, place: ["Local Disk (C:)", "Apps"], opens_with: null },
};
const one = { ...base, ...(items[kind] ?? items.pdf) };
const more = {
  facts: { pdf: [["Authors", "Sam"], ["Version", "1.4"], ["Pages", "81"], ["Resolution", "1024\u00d7748"], ["Security", "None"], ["Content Creator", "Pages and More"], ["Encoding software", "Garden Print 10.10.5 with colours"]],
    photo: [["Dimensions", "4032\u00d73024"], ["Device make", "Lumen"], ["Device model", "L2"], ["Aperture", "f/1.8"], ["Exposure time", "1/120 sec."], ["Where from", "https://example.com/evening.jpg"]], app: [["Version", "2.4.1"], ["Copyright", "\u00a9 Tools"]] }[kind] ?? [],
  mine: has("locked") ? "You can only read" : "You can read and write", rights: [{ name: "sam (Me)", who: "me", can: "Read & Write" }, { name: "Administrators", who: "group", can: "Read & Write" }, { name: "Everyone", who: "all", can: "Read only" }],
  programs: one.opens_with ? [{ id: "a", name: one.opens_with, icon: "a", main: true }, { id: "b", name: "Browser", icon: "b", main: false }, { id: "c", name: "Paint", icon: "c", main: false }] : [],
};
const BIN = "C:\\$Recycle.Bin\\S-1-5-21-1001\\", inBin = (p) => p.startsWith(BIN), away = (p, i) => `${BIN}$R${i}K2QX${/\.[^.\\]+$/.exec(p)?.[0] ?? ""}`;
const isDir = (p) => /Projects$|^[A-Z]:\\$|Drawings/.test(p ?? "") || inBin(p ?? "") && one.is_dir;
/** The picture of a path, small as an icon or `large` as what is in it. */
export const picture = (path, dir, large) => dir || isDir(path) ? folder : large && /\.jpg$/.test(path) ? scene(120, 80) : large && /\.pdf$/.test(path) ? plan : /^[a-c]$/.test(path) ? svg(`<rect x="6" y="6" width="52" height="52" rx="12" fill="${{ a: "#d9483b", b: "#2f7be0", c: "#3aa15c" }[path]}"/><circle cx="32" cy="32" r="13" fill="#fff"/>`) : paper(/\.jpg$/.test(path ?? "") ? '<circle cx="26" cy="33" r="4" fill="#f0a13c"/><path d="M17 50l10-10 7 6 6-5 8 9z" fill="#5a9be0"/>' : lines);

const fails = (name) => { const why = window.__fail?.(name); if (why) return Promise.reject(why); };
const put = (all) => { for (const [name, f] of Object.entries(all)) samples[name] = (a) => { (window.__calls ??= []).push([name, a]); return fails(name) ?? f(a ?? {}); }; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const tagged = () => ({ colors: ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"], of: one.tags.length ? { [one.path]: one.tags } : {} });
const job = { run: 1, verb: P.get("verb") ?? "copied", path: doc + "\\House and Garden copy.pdf", name: has("long") ? "Minutes of the meeting about the new workshop building.docx" : "House and Garden copy.pdf", is_dir: false, count: +(P.get("count") ?? 1), to: "Desktop", part: has("start") ? null : +(P.get("part") ?? .3753), bytes: 111631362, left: has("start") ? null : 10, stops: has("stops") };
if (has("runs")) { const t = setInterval(() => { job.part = Math.min(1, (job.part ?? 0) + .02); job.left = Math.round((1 - job.part) * 30); emitMock("copy-at", { ...job }); if (job.part === 1) clearInterval(t); }, 200); }

const begins = (what) => ({ what, arg: what === "info" ? { paths: kind === "many" ? [items.pdf.path, items.photo.path, items.folder.path, doc + "\\a.txt", doc + "\\b.txt", doc + "\\c.txt", doc + "\\d.txt"].slice(0, +(P.get("n") ?? 7)) : [one.path] } : what === "copy" ? { work: 1, run: 1 } : { work: 1, ask: 1 } });
put({
  small_start: () => { const what = P.get("what"), start = begins(what); if (!has("binned") || what !== "info") return start; const real = start.arg.paths; return { what, arg: { paths: real.map(away), names: real.map((p) => p.split("\\").pop()), binned: true } }; },
  small_open: () => null, small_size: () => null, small_close: () => { document.documentElement.dataset.closed = ""; return null; },
  info: ({ path }) => kind === "gone" ? Promise.reject("This item is not there any more.") : { ...structuredClone(one), path, ...(path !== one.path ? { name: path.split("\\").pop() } : {}), ...(inBin(path) ? { name: path.split("\\").pop(), place: ["Trash"] } : {}) },
  info_more: () => wait(60).then(() => structuredClone(more)),
  info_count: async () => { if (!has("still")) { await wait(80); return { size: 1284221190, on_disk: 1290011648, files: 1204, folders: 88 }; } emitMock("info-count", { size: 640221190, on_disk: 640300000, files: 604, folders: 41 }); return new Promise(() => {}); },
  info_mark: ({ locked, hidden }) => { if (locked != null) one.read_only = locked; if (hidden != null) one.hidden = hidden; return null; },
  info_note: ({ note }) => { one.note = note; return null; }, info_app: ({ id }) => { one.app = id; return null; }, info_choose: () => null,
  tags_get: tagged, tags_set: ({ tags }) => { one.tags = tags; emitMock("tags-changed", tagged()); return tagged(); },
  file_do: ({ paths, name }) => { const p = paths[0].replace(/[^\\]+$/, name); Object.assign(one, { path: p, name }); return [p]; },
  copy_state: () => ({ ...job }), copy_stop: () => null, copy_hide: () => { document.documentElement.dataset.hidden = ""; return null; },
  replace_state: () => ({ path: job.path, name: has("long") ? "Minutes of the meeting about the new workshop building, second draft with all remarks of the engineers and the neighbours.docx" : has("folders") ? "Drawings" : job.name, folders: has("folders"), newer: has("newer") ? true : has("older") ? false : null, moves: has("moves"), more: has("more") }), replace_answer: () => null,
});

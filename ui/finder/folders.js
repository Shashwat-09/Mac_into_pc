// Folder and drive pictures: from the app, and for samples drawn here in the same way. Light from above: a back flap with a tab, a sheet of paper (none in the desktop folder), a lighter front plate.
import { live, iconUrl, packUrl, sharp } from "../bridge.js";

const uri = (body) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">${body}</svg>`);
const line = (d, w = 3) => `<g fill="none" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round">${d}</g>`;
// Signs pressed into the front plate, around 64,72 and as large as they lie on it. The same as MARKS in app/src/icons/files.rs: change both.
const SIGNS = {
  desktop: line('<rect x="40.3" y="53.8" width="47.6" height="36.4" rx="6.5"/><path d="M41 61h46"/>') + '<rect x="48.6" y="77" width="31" height="7.4" rx="2.6" stroke="none"/>',
  documents: line('<path d="M52.2 50.3h13.2L80.8 65.7v23.2a4.5 4.5 0 0 1-4.5 4.5H52.2a4.5 4.5 0 0 1-4.5-4.5V54.8a4.5 4.5 0 0 1 4.5-4.5zM64.6 51v11.5a4 4 0 0 0 4 4H80"/>'),
  downloads: line('<circle cx="64" cy="72" r="20.3"/><path d="M64 62.5v18M55.8 72.9L64 80.8l8.2-7.9"/>'),
  pictures: line('<rect x="40.3" y="54" width="47.6" height="36" rx="5.5"/><path d="M42 85.8l13-12.9 10 9.2 7-6.4 14 12"/>') + '<circle cx="74" cy="64.3" r="4" stroke="none"/><path d="M41 86.5L55 72.9l10 9.2 7-6.4 15 12.8c-1 1-2.6 1.5-4.6 1.5H45.8c-2.3 0-4.2-1.4-4.8-3.5z" stroke="none"/>',
  music: line('<path d="M55.4 89V56.2l23.4-6v33"/>') + '<path d="M55.4 56.2l23.4-6v8.6l-23.4 6z" stroke="none"/><ellipse cx="49.4" cy="89.2" rx="7.4" ry="6" stroke="none"/><ellipse cx="72.8" cy="83.7" rx="7.4" ry="6" stroke="none"/>',
  videos: line('<rect x="40.3" y="53.8" width="47.6" height="36.4" rx="4.5"/><path d="M48.3 54v36M79.9 54v36M48.3 72h31.6"/>') + line('<path d="M40.3 61.1h8M40.3 68.4h8M40.3 75.6h8M40.3 82.9h8M79.9 61.1h8M79.9 68.4h8M79.9 75.6h8M79.9 82.9h8"/>', 2.2),
  apps: line('<path d="M47.3 91L64 53.3 80.7 91M53.8 78h20.4"/>'),
  home: line('<path d="M42 71.8L64 53l22 18.8M48.7 67.4V91h30.6V67.4M59 91V79h10v12"/>'),
  cloud: line('<path d="M52 87.5h25a9.5 9.5 0 0 0 1.3-18.9 14.7 14.7 0 0 0-28.1-2A10.6 10.6 0 0 0 52 87.5z"/>'),
  people: line('<circle cx="56.9" cy="62.5" r="7.6"/><path d="M41.7 89.1c0-9 6.6-14.7 15.2-14.7s15.2 5.7 15.2 14.7zM71.6 55.4a7.6 7.6 0 1 1 3.3 14.5M77.8 75.3c5.7 1.4 9 6.7 9 13.8h-6.7"/>'),
};
const NAMES = { desktop: "desktop", documents: "documents", downloads: "downloads", pictures: "pictures", photos: "pictures", music: "music", videos: "videos", movies: "videos", onedrive: "cloud", "google drive": "cloud", dropbox: "cloud", applications: "apps", public: "people", "program files": "apps", "program files (x86)": "apps" };
const drawn = {};
const draw = (sign = "") => drawn[sign] ??= uri(`<defs>
<linearGradient id="b" gradientUnits="userSpaceOnUse" y1="17" x2="0" y2="42"><stop stop-color="#79bfe6"/><stop offset="1" stop-color="#529fd4"/></linearGradient>
<linearGradient id="f" x2="0" y2="1"><stop stop-color="#8fd1f7"/><stop offset=".5" stop-color="#79c0ea"/><stop offset="1" stop-color="#62addd"/></linearGradient>
<linearGradient id="e" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".5"/><stop offset=".2" stop-color="#fff" stop-opacity=".1"/><stop offset=".9" stop-color="#1d5f8e" stop-opacity=".05"/><stop offset="1" stop-color="#1d5f8e" stop-opacity=".3"/></linearGradient>
<linearGradient id="m" gradientUnits="userSpaceOnUse" y1="34" x2="0" y2="111"><stop stop-color="#7ab2d2"/><stop offset=".5" stop-color="#67a3c7"/><stop offset="1" stop-color="#5393bc"/></linearGradient>
<filter id="s" x="-10%" y="-10%" width="120%" height="130%"><feDropShadow dx="0" dy="1" stdDeviation="1.300" flood-color="#04223c" flood-opacity=".3"/></filter></defs>
<g filter="url(#s)"><path d="M6 27c0-6 4-10 10-10h23.500c3.400 0 5.800 1 8.200 3.200l2.600 2.300c2 1.800 3.900 2.500 6.700 2.500h55c6 0 10 4 10 10v60H6z" fill="url(#b)"/>
${sign === "desktop" ? "" : '<rect x="10.500" y="29.500" width="107" height="20" rx="4" fill="#fdfeff"/>'}
<rect x="6" y="34" width="116" height="77" rx="8.500" fill="url(#f)"/></g>
<rect x="6.600" y="34.600" width="114.800" height="75.800" rx="7.900" fill="none" stroke="url(#e)" stroke-width="1.200"/>
${SIGNS[sign] ? `<g stroke="#fff" fill="#fff" opacity=".3" transform="translate(0 1)">${SIGNS[sign]}</g><g stroke="url(#m)" fill="url(#m)">${SIGNS[sign]}</g>` : ""}`);

// A box seen from the front: silver inside the PC, orange when it can be taken away, blue on the network.
const metal = ([a, b, c, d, lamp], mark) => uri(`<defs><linearGradient id="t" gradientUnits="userSpaceOnUse" y1="28" x2="0" y2="80"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient><linearGradient id="l" x2="0" y2="1"><stop stop-color="${c}"/><stop offset="1" stop-color="${d}"/></linearGradient>
<clipPath id="c"><path d="M29 28h70c5 0 8 2 9.500 7l11 45v17c0 6-4 10-10 10h-91c-6 0-10-4-10-10V80l11-45c1.500-5 4.500-7 9.500-7z"/></clipPath><filter id="s" x="-10%" y="-10%" width="120%" height="130%"><feDropShadow dx="0" dy="2" stdDeviation="2" flood-opacity=".32"/></filter></defs>
<g filter="url(#s)"><g clip-path="url(#c)"><path d="M-2 28h124v80H-2z" fill="url(#t)"/><path d="M-2 80h124v27H-2z" fill="url(#l)"/><path d="M-2 80.600h124" stroke="#fff" stroke-opacity=".45"/></g></g>
<path d="M20 35c1.500-4.500 4.500-6 9-6h70c4.500 0 7 1.700 8.500 6" fill="none" stroke="#fff" stroke-opacity=".75" stroke-width="1.300"/><circle cx="105" cy="94" r="3.600" fill="${lamp}"/><g fill="none" stroke="#fff" stroke-opacity=".94" stroke-width="4" stroke-linecap="round" stroke-linejoin="round">${mark}</g>`);
const drives = {};
const drive = (sign) => drives[sign] ??= sign === "usb" ? metal(["#ffc068", "#f39327", "#df7c16", "#bd5f0b", "#ffe9c9"], '<path d="M64 71V40M58 46l6-6 6 6M64 64l-12-6v-6M64 59l12-6v-5"/>')
  : sign === "network" ? metal(["#86c6fb", "#3f93e6", "#2b74c9", "#1d559e", "#d3ecff"], '<circle cx="64" cy="54" r="16"/><path d="M48 54h32M64 38c-9.500 9.500-9.500 22.500 0 32M64 38c9.500 9.500 9.500 22.500 0 32"/>') : metal(["#f6f7f9", "#cbced5", "#adb1ba", "#878c96", "#36c759"], "");

// The PC: a flat screen in a silver frame on a foot.
const screen = uri(`<defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="#f6f7f9"/><stop offset=".8" stop-color="#dfe1e6"/><stop offset="1" stop-color="#bfc3cb"/></linearGradient><linearGradient id="b" x2="0" y2="1"><stop stop-color="#1f5fd6"/><stop offset=".55" stop-color="#4a9bf2"/><stop offset="1" stop-color="#9fdcff"/></linearGradient><linearGradient id="c" x2="0" y2="1"><stop stop-color="#8f949e"/><stop offset=".35" stop-color="#c3c7cf"/><stop offset="1" stop-color="#dadde3"/></linearGradient>
<clipPath id="g"><rect x="13" y="19" width="102" height="60" rx="3.500"/></clipPath><filter id="s" x="-10%" y="-10%" width="120%" height="130%"><feDropShadow dx="0" dy="2" stdDeviation="2" flood-opacity=".32"/></filter></defs>
<g filter="url(#s)"><path d="M51 92h26l3.500 15H47.500z" fill="url(#c)"/><rect x="39" y="106" width="50" height="5" rx="2.500" fill="#d3d6dc"/><rect x="9" y="15" width="110" height="78" rx="7" fill="url(#a)"/></g>
<g clip-path="url(#g)"><path d="M13 19h102v60H13z" fill="url(#b)"/><path d="M0 66c22-22 44-20 66-6s42 8 62-10v40H0z" fill="#2f7fe6" opacity=".62"/><path d="M0 78c26-16 48-10 70-2s40 4 58-8v24H0z" fill="#1b55bd" opacity=".62"/></g>
<rect x="9.700" y="15.700" width="108.600" height="76.600" rx="6.300" fill="none" stroke="#fff" stroke-opacity=".55" stroke-width=".800"/>`);

let pack = false, turn = "";
/** True when folders have another picture than before. Ask again after the settings changed. */
export const findPack = async () => {
  if (live) { await null; const now = iconUrl(""), other = turn !== now; turn = now; return other; } // its number changes with the style and the pack
  return new Promise((done) => {
    const img = new Image(), end = (v) => { const other = pack !== v; pack = v; done(other); };
    img.onload = () => end(true); img.onerror = () => end(false); img.src = packUrl("Folder", 128);
  });
};
const signs = {};
/** Signs of places by path, so that folders keep theirs when Windows speaks another language. */
export const learn = (places) => { for (const p of [...places.favourites, ...places.cloud, ...places.drives]) signs[p.path.toLowerCase()] = p.sign; };
export const isDrive = (path) => /^[a-z]:\\?$/i.test(path);
/** The address of the picture of a folder or drive: `entry` needs `path` and `name`. The app draws it (app/src/icons/files.rs), in the icon style of the
    settings, with the folder of the pack or ours, and with the icon that a folder may have of its own. In a sample the same drawing comes from here. */
export function folderIcon(entry, size = 64) {
  const path = (entry.path ?? "").toLowerCase(), known = signs[path], box = ["drive", "usb", "network"].includes(known) ? known : "";
  const sign = known in SIGNS ? known : NAMES[(entry.name ?? "").toLowerCase()];
  const px = sharp(size);
  if (path === "mac_into_pc:computer") return live ? iconUrl(path, px) : screen;
  if (live) return box ? iconUrl(`mac_into_pc:drive:${box}`, px) : isDrive(path) ? iconUrl(entry.path, px) : `${iconUrl(/^([a-z]:|\\)\\/i.test(path) ? entry.path : "mac_into_pc:folder", px)}&dir=${sign ?? 1}`;
  if (box || isDrive(path)) return drive(box || "drive");
  return pack ? packUrl("Folder", px) : draw(sign);
}

// ---------- pictures that stand in ----------
// When Windows is slow with an icon the app sends another one for the time being. It is a row higher than wide: that is all a picture can tell. A real icon may
// have that shape by chance, so the next answer is read together with what the app says about it: only one that stands in may not be kept.
// Asked again after 4, 19 and 79 seconds, then every five minutes, and never while nobody looks. Where nothing comes at all, three times.
const PAUSES = [4000, 15000, 60000], REST = 300000, MOST = 500, late = new Map(); let timer = 0;
const standsIn = (w, h) => w > 0 && h === w + 1;
function wake() {
  clearTimeout(timer); timer = 0; if (document.hidden) return;
  const now = performance.now(); let next = Infinity;
  for (const l of late.values()) {
    if (l.empty >= PAUSES.length) l.on.clear();   // given up: nobody is held for it any longer
    if (l.good || l.busy || !l.on.size) continue;
    for (const [img, wanted] of l.on) if (!wanted()) l.on.delete(img);
    if (!l.on.size) continue;
    if (l.due <= now) again(l); else next = Math.min(next, l.due);
  }
  if (next < Infinity) timer = setTimeout(wake, next - now + 20);
}
async function again(l) {
  l.busy = true; l.tries++;
  const url = `${l.url}&again=${l.tries}`; let came = false, real = false;
  try {
    const answer = await fetch(url);
    if (answer.ok) { const p = await createImageBitmap(await answer.blob()); came = true; real = !(standsIn(p.width, p.height) && /no-store/.test(answer.headers.get("cache-control"))); p.close(); }
  } catch { /* nothing came */ }
  l.busy = false; l.empty = came ? 0 : l.empty + 1; l.due = performance.now() + (PAUSES[l.tries] ?? REST);
  if (real) { l.good = url; put(l); }
  wake();
}
const put = (l) => { for (const [img, wanted] of l.on) if (wanted()) img.src = l.good; l.on.clear(); };
/** For a picture that has come: when it only stands in, the real one is put into it as soon as the app has it. `wanted` says whether it is still needed.
    `failed`: nothing came, which may be better a moment later. Pictures in the page are seen by themselves. */
export function followIcon(img, wanted = null, failed = false) {
  const url = img.src; if (!url.includes("/icon?") || url.includes("&again=") || !(failed || standsIn(img.naturalWidth, img.naturalHeight))) return;
  let l = late.get(url);
  if (l?.empty >= PAUSES.length) { if (performance.now() < l.due + REST) return; late.delete(url); l = null; }   // nothing ever came: tried anew much later
  if (!l) {
    // Those that nobody shows any more make room.
    if (late.size >= MOST) for (const [k, o] of late) { if (!o.on.size && !o.busy) late.delete(k); if (late.size < MOST * .8) break; }
    late.set(url, l = { url, on: new Map(), tries: 0, empty: 0, due: performance.now() + PAUSES[0], good: "", busy: false });
  }
  l.on.set(img, wanted ?? (() => img.isConnected && img.src === url)); l.good ? put(l) : wake();
}
if (live) { document.addEventListener("load", (e) => { if (e.target?.tagName === "IMG") followIcon(e.target); }, true); document.addEventListener("visibilitychange", wake); }

// Signs that our font does not have, on a field of 16. As text for innerHTML there is no need: they are built here once and copied.
const LINES = {
  duplicate: '<rect x="2.300" y="2.300" width="8.200" height="8.200" rx="1.800"/><path d="M12.200 5.500h.200a1.400 1.400 0 0 1 1.400 1.400v5.500a1.400 1.400 0 0 1-1.400 1.400H6.900a1.400 1.400 0 0 1-1.400-1.400v-.200M6.400 4.600v3.600M4.600 6.400h3.600"/>',
  eject: '<path d="M8 3.200l5 5.600H3z"/><path d="M3 12.500h10"/>', group: '<path d="M2.500 3.500h4v3.200h-4zM2.500 9.300h4v3.200h-4zM9.200 4.200h4.300M9.200 6.300h2.800M9.200 10h4.300M9.200 12.100h2.800"/>',
  drive: '<path d="M4 3.500h8l1.800 6v3H2.200v-3z"/><path d="M2.200 9.500h11.600M11.300 11h.1"/>', usb: '<rect x="4.500" y="6.300" width="7" height="7.200" rx="1.500"/><path d="M6 6.300V2.600h4v3.700"/>',
  gallery: '<rect x="1.300" y="2.900" width="13.400" height="7" rx="1.500"/><path d="M2.200 12.700h.010M5.100 12.700h.010M8 12.700h.010M10.900 12.700h.010M13.800 12.700h.010" stroke-width="1.700" stroke-linecap="square"/>', sort: '<path d="M4.800 3v10M2.600 10.800L4.800 13 7 10.800M11.200 13V3M9 5.200L11.200 3l2.200 2.200"/>',
  // toolbar
  columns: '<rect x="1.300" y="2.500" width="13.400" height="11" rx="1.800"/><path d="M5.900 2.500v11M10.100 2.500v11"/>',
  groups: '<g stroke-width="1.100"><path d="M1.500 1.500h13M1.500 8.950h13"/><rect x="1.600" y="3.750" width="3.300" height="3.050" rx=".8"/><rect x="6.350" y="3.750" width="3.300" height="3.050" rx=".8"/><rect x="11.100" y="3.750" width="3.300" height="3.050" rx=".8"/><rect x="1.600" y="11.200" width="3.300" height="3.050" rx=".8"/><rect x="6.350" y="11.200" width="3.300" height="3.050" rx=".8"/><rect x="11.100" y="11.200" width="3.300" height="3.050" rx=".8"/></g>',
  send: '<path d="M5.600 6.200H4.500a1.400 1.400 0 0 0-1.400 1.400v5.400a1.400 1.400 0 0 0 1.400 1.400h7a1.400 1.400 0 0 0 1.400-1.400V7.600a1.400 1.400 0 0 0-1.400-1.400h-1.100M8 9.900V1.700M5.500 4L8 1.500 10.500 4"/>',
  tag: '<path d="M9.100 2h3.600a1.300 1.300 0 0 1 1.300 1.300v3.600a1.900 1.900 0 0 1-.550 1.350l-5.200 5.200a1.600 1.600 0 0 1-2.260 0L2.550 10a1.600 1.600 0 0 1 0-2.260l5.200-5.200A1.900 1.900 0 0 1 9.100 2z"/><circle cx="11.300" cy="4.700" r=".5"/>',
  small: '<path d="M3 5.800l5 5 5-5"/>', both: '<path d="M4 5.200L8 1.400l4 3.800M4 10.800l4 3.800 4-3.800"/>',
  // side
  people: '<circle cx="5.700" cy="5.300" r="2.200"/><path d="M1.300 12.900c0-2.600 1.900-4.200 4.400-4.200s4.400 1.600 4.400 4.200zM10.100 3.200a2.200 2.200 0 1 1 .9 4.200M11.700 8.800c1.900.3 3.100 1.800 3.100 4.100h-2"/>',
  letter: '<path d="M3 13.200L8 2.700l5 10.500M4.900 9.600h6.200"/>', desk: '<rect x="1.600" y="2.900" width="12.800" height="10.200" rx="1.900"/><path d="M1.900 5.600h12.200"/><path d="M5 10.500h6" stroke-width="1.700"/>',
  photo: '<rect x="1.600" y="2.900" width="12.800" height="10.200" rx="1.900"/><path d="M2 11.200l3.300-3.300 2.600 2.600 2.300-2.200 3.900 3.700"/><circle cx="10.700" cy="5.800" r=".8"/>',
  film: '<rect x="1.900" y="2.700" width="12.200" height="10.600" rx="1.600"/><path d="M4.900 2.700v10.600M11.100 2.700v10.600M4.900 8h6.200M1.900 6.200h3M1.900 9.800h3M11.100 6.200h3M11.100 9.800h3"/>',
  house: '<path d="M1.700 8L8 2.500 14.300 8M3.500 6.700v6.600h9V6.700M6.700 13.300V9.700h2.600v3.600"/>', sky: '<path d="M4.500 12.500h7.300a2.700 2.700 0 0 0 .4-5.370 4.100 4.100 0 0 0-7.900-.63A3 3 0 0 0 4.500 12.500z"/>',
  // what can be done with a picture
  pen: '<circle cx="8" cy="8" r="6.400"/><path d="M5.900 11.700l1.300-5.100L8 4.100l.8 2.500 1.300 5.100M6.500 9.500h3"/>', dots: '<circle cx="8" cy="8" r="6.400"/><path d="M5.200 8h.010M8 8h.010M10.800 8h.010" stroke-width="1.500"/>',
};
const NS = "http://www.w3.org/2000/svg";
export function lineSign(name) {
  const doc = new DOMParser().parseFromString(`<svg xmlns="${NS}" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.250" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${LINES[name]}</svg>`, "image/svg+xml");
  const s = document.importNode(doc.documentElement, true); s.classList.add("own"); return s;
}
export const hasLine = (name) => name in LINES;

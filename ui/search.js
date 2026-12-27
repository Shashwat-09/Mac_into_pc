// Search: a dark capsule with the field, and under it a sheet of glass with what was found. The best is on top; an answer
// (a sum, money, a time, the weather) is a large row. Capsules above the list show one kind only; four round buttons
// (or Ctrl+1 to 4) search one kind from the start.
import { iconUrl, keepDressing, live, sharp, thumbUrl } from "./bridge.js";
import "./finder/folders.js";                                 // an icon that only stands in gives way to the real one as soon as that is there
import { bytes } from "./finder/bar.js";
import { paint } from "./icons.js";
import { mockGlass } from "./popup.js";
import { el, ic, invoke, listen, setText, why } from "./panel/parts.js";
import { caret, spot } from "./spot.js";

const KEEP_MS = 10000, MOST = 30, BOLT = 0xE945, ENTER = 0xE751;
const html = document.documentElement, $ = (id) => document.getElementById(id);
const [sheet, input, only, kinds, found, caps, rows, list, extra, none, oops, say] = ["sheet", "q", "only", "kinds", "found", "caps", "rows", "list", "do", "none", "oops", "say"].map($);
html.dataset.theme ??= "dark"; html.dataset.skin ??= "glass"; // until dress() gets through
// How wide the picture of an icon is: whole pixels of the screen, and exactly these are asked for, so nothing is made soft. A tile is 103 of 128 of its picture.
const WIDE = { app: 36 * 128 / 103, paper: 36 * 1.1, shot: 36 };
const fitIcons = () => { for (const [name, css] of Object.entries(WIDE)) html.style.setProperty("--" + name, Math.round(css * devicePixelRatio) / devicePixelRatio + "px"); };
fitIcons();

let hits = [], sel = 0;      // hits in the order of the screen
let filter = null;           // one of FILTERS
let narrow = null;           // the name of one of CAPS: only this kind of what was found
let walked = false;          // the arrows are in the list: Space is Quick Look then, not a letter
let asked = 0, shown = 0;    // number of the last question, and of the question the list answers
let after = null;            // a key pressed before its answer came: runs as soon as the list is right
let busy = false, timer = 0, rest = 0;
let pics = new Map();        // icons of the list on screen, reused so they do not blink while typing
let mouse = null;            // last pointer position; null until a move has been seen since the pointer came in
let opening = 0, heard = false, closedAt = -Infinity;
let appList = null;          // the promise of all apps, asked once per opening
let dressed = null;

const dressing = keepDressing();
dressing.then((d) => { dressed = d; freshen(); });
const pop = spot(sheet, 520, dressing), caretMoved = caret(input);

const isAnswer = (h) => h.kind === "calc" || h.kind === "convert" || h.kind === "time";
/** The weather only with a reading: "Choose a place for the weather" is a row like the others. */
const isLarge = (h) => isAnswer(h) || (h.kind === "weather" && /^-?\d/.test(h.title));
const onDisk = (h) => h.kind === "file" || h.kind === "folder";
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- the kinds ----------
const TOGGLES = { dark: ["Dark Mode", "moon", "indigo"], awake: ["Keep Awake", "eye", "orange"], muted: ["Sound", "mute", "pink"], wifi: ["Wi-Fi", "wifi", "blue"], bluetooth: ["Bluetooth", "bluetooth", "blue"], lock: ["Lock Screen", "lock", "grey"] };
/** "dark=false" -> { name, value }; null for everything that is not on the list. */
function toggle(h) {
  const m = /^(\w+)=(true|false)$/.exec(h.target);
  return m && Object.hasOwn(TOGGLES, m[1]) ? { name: m[1], value: m[2] === "true" } : null;
}
/** Titles of commands are in title case, whoever found them. */
function titled(h) {
  if (h.kind !== "toggle") return h;
  const { name, value } = toggle(h);
  return { ...h, title: name === "lock" ? "Lock Screen" : name === "muted" ? (value ? "Mute Sound" : "Unmute Sound") : `Turn ${value ? "On" : "Off"} ${TOGGLES[name][0]}` };
}
const CHIPS = { file: ["file", "grey"], folder: ["folder", "blue"], app: ["apps", "blue"], setting: ["settings", "grey"], web: ["globe", "blue"], calc: ["calc", "orange"], convert: ["convert", "green"], time: ["clock", "indigo"], weather: ["cloud", "cyan"] };
const PAGES = [[/update/, "restart", "grey"], [/display|night/, "display", "blue"], [/sound|audio/, "volume2", "pink"], [/network|wifi/, "wifi", "blue"], [/bluetooth|devices/, "bluetooth", "blue"], [/personal|color|theme|background/, "palette", "cyan"], [/notif/, "bell", "red"], [/power|battery/, "power", "green"], [/apps|default/, "apps", "indigo"], [/privacy|signin/, "lock", "blue"], [/time|date|lang/, "clock", "grey"]];
const sign = (h) => h.kind === "toggle" ? TOGGLES[toggle(h).name].slice(1) : h.kind === "setting" ? PAGES.find(([r]) => r.test(h.target))?.slice(1) ?? CHIPS.setting : CHIPS[h.kind];
const known = (h) => h.kind === "toggle" ? !!toggle(h) : Object.hasOwn(CHIPS, h.kind);

/** The capsules above the results. The line for the web is an offer, not something that was found. */
const CAPS = [["Applications", "app"], ["Files", "file"], ["Folders", "folder"], ["Settings", "setting"], ["Actions", "toggle"], ["Calculator", "calc"], ["Conversion", "convert"], ["World Clock", "time"], ["Weather", "weather"]];
const kindOf = (name) => CAPS.find(([n]) => n === name)[1];

const TYPES = { pdf: "PDF document", doc: "Word document", docx: "Word document", xls: "Excel workbook", xlsx: "Excel workbook", ppt: "PowerPoint slides", pptx: "PowerPoint slides", txt: "Plain text", md: "Markdown text", csv: "Table", jpg: "JPEG image", tif: "TIFF image", zip: "Archive", "7z": "Archive", rar: "Archive", exe: "Program", msi: "Installer", dwg: "Drawing", dxf: "Drawing", rvt: "Revit model", skp: "SketchUp model" };
const SORTS = { image: "jpg jpeg png gif webp bmp heic tif tiff svg", video: "mp4 mov mkv avi webm wmv", audio: "mp3 m4a wav flac ogg aac" };
function fileType(h) {
  const ext = /\.([^.\\]{1,8})$/.exec(h.target)?.[1].toLowerCase();
  if (h.kind === "folder") return "Folder";
  if (!ext) return "File";
  const sort = Object.keys(SORTS).find((s) => SORTS[s].split(" ").includes(ext));
  return Object.hasOwn(TYPES, ext) ? TYPES[ext] : `${ext.toUpperCase()} ${sort ?? "file"}`;
}
const SHOWS = new RegExp(`\\.(?:${SORTS.image.replace(" svg", "")} ${SORTS.video} pdf)$`.replaceAll(" ", "|"), "i");   // files that are a picture themselves
/** The last folder says where a file is, the last two where another hit has the same name. The whole path is the tooltip. */
const place = (s, n) => s.replace(/^shell:/, "").split("\\").filter(Boolean).slice(-n).join(" \u203a ");
/** "Today, 6:27 PM", "Yesterday, 9:02 AM", "6/8/26, 4:26 PM". */
function when(seconds) {
  const d = new Date(seconds * 1000), day = (t) => new Date(t.getFullYear(), t.getMonth(), t.getDate()), days = Math.round((day(new Date()) - day(d)) / 864e5);
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit", hour12: !dressed?.settings()?.clock24 });
  return `${days === 0 ? "Today" : days === 1 ? "Yesterday" : d.toLocaleDateString(undefined, { dateStyle: "short" })}, ${time}`;
}
const SAYS = { app: "Application", setting: "Windows Settings", toggle: "Action" };
/** The second line: kind, size, date, place. The place is the last to be cut. */
function second(h) {
  if (!onDisk(h)) return [SAYS[h.kind] ?? h.subtitle];
  const twin = hits.some((o) => o !== h && o.title === h.title), where = place(h.subtitle, twin ? 2 : 1);
  return [el("span", { class: "cut facts" }, [fileType(h), h.size && bytes(h.size), h.modified && when(h.modified)].filter(Boolean).join(" \u00b7 ")), ...(where ? [el("span", { class: "cut place" }, " \u00b7 ", ic("folder"), where)] : [])];
}

// ---------- one kind only ----------
const plain = (s) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
const search = async (q, of) => await invoke("search", { q, kinds: of }) ?? [];

/** All apps, not only the few among the best nine. Without a question: the most used first. */
async function findApps(q) {
  const all = await (appList ??= invoke("apps").catch((e) => { appList = null; throw e; })), parts = plain(q).split(/\s+/).filter(Boolean);
  const uses = parts.length ? {} : (await invoke("grid_get").catch(() => null))?.uses ?? {};
  const rank = (name) => {
    const n = plain(name), words = n.split(/[^\p{L}\p{M}\p{N}]+/u), whole = parts.join(" ");
    return n.startsWith(whole) ? 0 : words.some((w) => w.startsWith(whole)) ? 1 : parts.every((p) => words.some((w) => w.startsWith(p))) ? 2 : parts.every((p) => n.includes(p)) ? 3 : 9;
  };
  return all.map((a) => [rank(a.name), -(uses[a.target] ?? 0), a]).filter(([r]) => r < 9)
    .sort((x, y) => x[0] - y[0] || x[1] - y[1] || x[2].name.localeCompare(y[2].name)).slice(0, MOST)
    .map(([, , a]) => ({ kind: "app", title: a.name, subtitle: "App", target: a.target }));
}
/** Without a question: the newest files of the folder on the dock. */
async function findFiles(q) {
  if (q) return search(q, ["file", "folder"]);
  const folder = dressed?.settings()?.pins?.find((p) => p.kind === "folder");
  if (!folder) return [];
  const items = await invoke("folder_items", { path: folder.target, limit: MOST }).catch(() => []);
  return items.map((i) => ({ kind: i.is_dir ? "folder" : "file", title: i.name, subtitle: folder.target, target: i.path, size: i.is_dir ? null : i.size, modified: i.modified }));
}
async function findActions(q) {
  const [s, more] = await Promise.all([invoke("status").catch((e) => { if (!q) throw e; return null; }), q ? search(q, ["toggle", "weather", "calc", "convert", "time"]) : []]);
  const now = s ? { dark: s.dark_mode, awake: s.keep_awake, muted: s.volume?.muted, wifi: s.wifi?.available ? s.wifi.on : null, bluetooth: s.bluetooth?.available ? s.bluetooth.on : null, lock: false } : {};
  const own = Object.keys(TOGGLES).filter((n) => now[n] != null).map((n) => titled({ kind: "toggle", subtitle: "Mac_into_pc", target: `${n}=${!now[n]}` }));
  const parts = plain(q).split(/\s+/);
  return [...more, ...own.filter((h) => !more.some((m) => m.target === h.target) && parts.every((p) => plain(h.title).includes(p)))];
}
const COMMON = [["Bluetooth & Devices", "bluetooth"], ["Display", "display"], ["Installed Apps", "appsfeatures"], ["Network & Internet", "network"], ["Notifications", "notifications"], ["Personalization", "personalization"], ["Power & Battery", "powersleep"], ["Sound", "sound"], ["Windows Update", "windowsupdate"]];
const findSettings = async (q) => q ? search(q, ["setting"]) : COMMON.map(([title, page]) => ({ kind: "setting", title, subtitle: "Windows settings", target: "ms-settings:" + page }));

const FILTERS = [
  { name: "Applications", icon: "apps", find: findApps },
  { name: "Files", icon: "folder", find: findFiles, hint: "Type the name of a file or folder." },
  { name: "Actions", icon: BOLT, find: findActions },
  { name: "Settings", icon: "settings", find: findSettings },
];
kinds.append(...FILTERS.map((f, i) => el("button", { class: "round", type: "button", "aria-label": f.name, title: `${f.name} (Ctrl+${i + 1})`, onclick: () => choose(f) }, ic(f.icon))));
function choose(f) {
  filter = f; narrow = null;
  only.hidden = !f;
  only.replaceChildren(...(f ? [ic(f.icon), f.name, el("button", { type: "button", "aria-label": `Stop searching only ${f.name}`, title: "Search everything", onclick: () => choose(null) }, ic("close"))] : []));
  input.setAttribute("aria-label", f ? `Search ${f.name}` : "Search");
  input.focus();
  ask();
}

// ---------- asking ----------
async function ask() {
  const q = input.value.trim(), n = ++asked, f = filter;
  if (!q) narrow = null;
  const one = narrow;
  after = null; busy = false; walked = false; clearTimeout(timer); clearTimeout(rest); hush();
  kinds.hidden = !!(f || q);
  if (!q && !f) return show([], n);
  let all = [], got = [], words = (!q && f?.hint) || "No Results";
  // One kind only: the app finds more of it than stood among the best of all.
  try { [all, got] = await Promise.all([f ? f.find(q) : invoke("search", { q: input.value }), one ? search(q, [kindOf(one)]) : null]); }
  catch { all = got = []; words = "Search is not ready yet. Try again in a moment."; }
  if (n !== asked) return;
  if (!f) drawCaps(all ?? [], one);
  show((one ? got : all) ?? [], n, words);
}

/** Best first; an answer always is. */
function arrange(got) {
  got = got.filter(known).slice(0, MOST).map(titled);
  const best = input.value.trim() && got.find(isAnswer);
  return best ? [best, ...got.filter((h) => h !== best)] : got;
}
/** The kinds that were found. The chosen one stays, so that it can be taken back. */
function drawCaps(all, one) {
  const here = CAPS.filter(([name, kind]) => name === one || all.some((h) => h.kind === kind && known(h))).map(([name]) => name);
  if (caps.childElementCount !== here.length || here.some((name, i) => caps.children[i].textContent !== name)) {
    const at = document.activeElement?.parentNode === caps ? document.activeElement.textContent : null;
    caps.replaceChildren(...here.map((name) => el("button", { type: "button", onclick: () => { narrow = narrow === name ? null : name; ask(); } }, name)));
    if (at) ([...caps.children].find((b) => b.textContent === at) ?? input).focus();
  }
  for (const b of caps.children) b.setAttribute("aria-pressed", String(b.textContent === one));
}

// ---------- drawing ----------
/** `words` is the line shown when there is a question but no hit. The old list stays until this answer is in, so it never blinks. */
function show(got, n, words = "") {
  const old = pics;
  pics = new Map();
  hits = arrange(got);
  shown = n;
  list.replaceChildren(...hits.map((h, i) => { const e = row(h, i, old); e.id = "o" + i; e.dataset.i = i; e.setAttribute("role", "option"); return e; }));
  const empty = !hits.length && !!words;
  setText(none, empty ? words : ""); none.hidden = !empty;
  setText(say, empty ? words : hits.length ? `${hits.length} result${hits.length > 1 ? "s" : ""}` : "");
  rows.hidden = !hits.length;
  caps.hidden = !!filter || !input.value.trim() || !caps.childElementCount;
  piece();
  input.setAttribute("aria-expanded", String(!!hits.length));
  select(0);
  const big = list.querySelector(".big .name");
  if (big && big.offsetHeight > 40) big.classList.add("long");
  shoot();
  if (after) { const f = after; after = null; f(); }
}
/** The lower piece is there while it has something to say. */
function piece() { found.hidden = rows.hidden && none.hidden && oops.hidden; }

function row(h, i, old) {
  // The most likely answer is large; one further down is a row like the others.
  const large = !i && isLarge(h), sub = el("div", { class: "sub cut", title: onDisk(h) ? h.target : null }, ...second(h)), name = large ? el("div", { class: "name" }, h.title) : called(h);
  const act = isAnswer(h) ? [el("div", { class: "act" }, el("span", {}, "Copy"), ic(ENTER))] : h.kind === "toggle" ? [el("div", { class: "act run" }, ic("play"))] : [];
  return el("div", { class: `hit${large ? " big" : ""}${onDisk(h) ? " disk" : ""}` }, picture(h, old), el("div", { class: "words" }, ...(large && isAnswer(h) ? [sub, name] : [name, sub])), ...act);
}

function chip(h) {
  const [name, color] = sign(h), c = el("span", { class: "pic chip" }, ic(name));
  c.style.setProperty("--c", `var(--${color})`);
  return c;
}
const icon = (h, cls, css, failed) => {
  const img = el("img", { class: cls, alt: "", draggable: "false", src: iconUrl(h.target, sharp(css)), "data-icon": h.target, "data-css": css });
  img.addEventListener("error", failed(img));
  return img;
};
function picture(h, old) {
  if (h.kind !== "app" && !onDisk(h)) return chip(h);
  let pic = old.get(h.target);
  old.delete(h.target);
  if (!pic) {
    const gone = (img) => () => { pics.delete(h.target); img.replaceWith(chip(h)); }, plain = () => icon(h, `pic ${h.kind === "app" ? "tiled" : "paper"}`, h.kind === "app" ? WIDE.app : WIDE.paper, gone);
    if (h.kind === "file" && SHOWS.test(h.target)) {
      pic = el("span", { class: "maybe wait" }, plain());
      pic.shoot = () => {
        const img = el("img", { alt: "", draggable: "false", src: thumbUrl(h.target, sharp(WIDE.shot)) });
        img.decode().then(() => pic.replaceChildren(el("span", { class: "shot" }, img, icon(h, "kind", 16, (i) => () => i.remove())))).catch(() => {});   // without one its icon stays
      };
    } else pic = plain();
  }
  pics.set(h.target, pic);
  return pic;
}

/** A picture, film or PDF shows itself, but only when the typing rests and only if it is in sight: each of them is work for the app. Until then its icon stands there. */
function shoot() {
  clearTimeout(rest);
  rest = setTimeout(() => {
    const l = list.getBoundingClientRect();
    for (const pic of list.querySelectorAll(".wait")) {
      const r = pic.parentNode.getBoundingClientRect();
      if (r.bottom > l.top && r.top < l.bottom) { pic.classList.remove("wait"); pic.shoot(); }
    }
  }, 250);
}
/** The name; a long one of a file in two pieces, so that only its middle is cut. */
function called(h) {
  const t = h.title;
  if (!onDisk(h) || t.length < 20) return el("div", { class: "name cut", title: t }, t);
  let at = t.length - Math.min(14, Math.ceil(t.length / 3));
  for (let k = at; k < t.length - 6; k++) if (/[\s_-]/.test(t[k - 1])) { at = k; break; }   // best at the start of a word
  while (at > 0 && /^[\udc00-\udfff\p{M}\u200d]/u.test(t[at])) at--;   // never between a letter and its sign
  return el("div", { class: "name mid", title: t }, el("span", { class: "cut" }, t.slice(0, at)), el("span", {}, t.slice(at)));
}

const options = () => [...list.children];
/** Scrolls the list alone: scrollIntoView would also move the page while the window is still growing. */
function reach(row) {
  if (!row) return;
  const r = row.getBoundingClientRect(), l = list.getBoundingClientRect(), air = 12;
  if (r.top - air < l.top) list.scrollTop += r.top - air - l.top;
  else if (r.bottom + air > l.bottom) list.scrollTop += r.bottom + air - l.bottom;
}
function select(i, scroll = true) {
  sel = i;
  options().forEach((e, k) => { e.setAttribute("aria-selected", String(k === i)); e.classList.toggle("hot", k === i); });
  if (hits.length) input.setAttribute("aria-activedescendant", "o" + i); else input.removeAttribute("aria-activedescendant");
  if (scroll) i ? reach($("o" + i)) : (list.scrollTop = 0);
  offer(hits[i]);
}

// ---------- what else can be done with a file ----------
/** Two round buttons on the chosen row. They lie over the list, because an option of a list may hold no buttons. */
function offer(h) {
  const file = h && onDisk(h) ? h : null;
  if (!file && extra.contains(document.activeElement)) input.focus();
  extra.hidden = !file;
  if (!file) return;
  extra.setAttribute("aria-label", `Actions for ${file.title}`);
  follow();
}
const follow = () => { const r = $("o" + sel); if (r && !extra.hidden) extra.style.top = r.offsetTop - list.scrollTop + "px"; };
list.addEventListener("scroll", () => { follow(); shoot(); }, { passive: true });
extra.addEventListener("wheel", (e) => { list.scrollTop += e.deltaMode ? e.deltaY * 20 : e.deltaY; }, { passive: true });   // they lie over the list, not in it
const button = (sign, label, keys, go) => el("button", { class: "round s", type: "button", "aria-label": label, title: `${label} (${keys})`, onclick: go }, ic(sign));
extra.append(button("eye", "Quick Look", "Ctrl+Space", () => preview()), button("folder", "Show in Finder", "Ctrl+Enter", () => run(sel, "reveal")));

// ---------- doing ----------
/** One plain sentence at the foot of the sheet. Rust's words when they are short. */
function fail(e, words) { oops.hidden = false; setText(oops, why(e, words)); piece(); }
function hush() { oops.hidden = true; setText(oops, ""); piece(); }

function job(h, how) {
  if (how === "reveal") return invoke("reveal", { path: h.target });
  if (h.kind === "weather") return invoke("open_panel", { view: "weather", x: Math.round(screen.width / 2 - 176) }); // the panel is 352 wide; without a place it asks for one
  if (h.kind === "toggle") return toggle(h).name === "lock" ? invoke("lock_begin") : invoke("set_control", toggle(h));
  return invoke("launch", { target: h.target });
}

async function run(i, how = "open") {
  const h = hits[i];
  if (!h || busy || !pop.open) return;               // a second Enter while the sheet fades runs nothing
  if (i !== sel) select(i);
  hush();
  if (how === "open" && isAnswer(h)) return copy(i, true);
  busy = true;
  const mine = opening, n = asked, ours = h.kind === "toggle" || h.kind === "weather";
  // Wait for a quick "no" from Windows, but do not hang around while a slow app starts.
  try { await Promise.race([job(h, how), pause(ours ? 3000 : 300)]); }
  catch (e) {
    if (n === asked) { busy = false; fail(e, h.kind === "toggle" ? (toggle(h).name === "lock" ? "Windows did not lock." : "That switch did not change.") : h.kind === "weather" ? "The weather could not open." : "Windows could not open this."); }
    return;
  }
  if (mine === opening && pop.open) close(); // it may have closed already, when the new window took the focus
}

async function copy(i, leave) {
  busy = true;
  const n = asked, act = $("o" + i)?.querySelector(".act > span"), before = act?.textContent;
  try { await navigator.clipboard.writeText(hits[i].target); }
  catch { if (n === asked) { busy = false; fail(null, "The answer could not be copied."); } return; }
  if (n !== asked) return;
  if (act) setText(act, "Copied");
  setText(say, "Copied");
  clearTimeout(timer);
  timer = setTimeout(leave ? close : () => { if (act) setText(act, before); }, leave ? 700 : 1500);
  if (!leave) busy = false;
}

async function close() {
  clearTimeout(timer);
  busy = true;                                       // until opened() hears that the window is gone
  try { await invoke("close_me"); } catch (e) { busy = false; fail(e, "Search could not close."); }
}
function clear() { input.value = ""; caretMoved(); choose(null); }

function preview() {
  const h = hits[sel];
  if (!h || !onDisk(h)) return;
  hush();
  invoke("quicklook", { path: h.target }).catch((e) => { if (hits[sel] === h) fail(e, "This file cannot be previewed."); });
}

const soon = (f) => { if (shown === asked) f(); else after = f; };

// ---------- keys and mouse ----------
input.addEventListener("input", ask);
input.addEventListener("pointerdown", () => { walked = false; });

/** 1 to `most`, for the keys above the letters; else 0. */
function digit(e, most) {
  const d = e.code.startsWith("Numpad") ? 0 : +(/^[1-9]$/.test(e.key) ? e.key : /^Digit([1-9])$/.exec(e.code)?.[1] ?? 0);
  return d <= most ? d : 0;
}
addEventListener("keydown", (e) => {
  if (e.isComposing) return;
  const onButton = e.target.closest?.("button"), bare = !e.ctrlKey && !e.altKey && !e.metaKey, space = e.code === "Space" || e.key === " ";
  const done = () => e.preventDefault();
  if (/^(ArrowLeft|ArrowRight|Home|End)$/.test(e.key)) walked = false;          // back in the text
  if (e.key === "Enter" && e.repeat) done();
  else if (onButton && bare && (e.key === "Enter" || space)) return; // the button does its own work
  else if (e.altKey && !e.ctrlKey && digit(e, 9)) { const i = digit(e, 9) - 1; done(); soon(() => run(i)); }
  else if (e.ctrlKey && !e.altKey && !e.shiftKey && digit(e, FILTERS.length)) { done(); const f = FILTERS[digit(e, 9) - 1]; if (!e.repeat) choose(f === filter ? null : f); }
  else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    done(); input.focus();
    if (hits.length) { hush(); walked = true; select((sel + (e.key === "ArrowDown" ? 1 : hits.length - 1)) % hits.length); }
  }
  else if (e.key === "Enter") {
    done();
    if (e.altKey) soon(preview);
    else if (e.ctrlKey) soon(() => { if (hits[sel] && onDisk(hits[sel])) run(sel, "reveal"); });
    else soon(() => run(sel));
  }
  else if (e.ctrlKey && space) { done(); soon(preview); }
  else if (space && bare && !e.shiftKey && walked && hits[sel] && onDisk(hits[sel])) { done(); if (!e.repeat) preview(); }
  else if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "c") {
    if (input.selectionStart === input.selectionEnd) { done(); soon(() => { if (hits[sel] && isAnswer(hits[sel]) && !busy) copy(sel, false); }); }
  }
  else if (e.key === "Escape") { done(); input.focus(); if (input.value || filter) clear(); else close(); }
  else if (e.key === "Backspace" && filter && !input.value && !e.repeat) { done(); choose(null); }
  else if (e.key === "Tab") {
    done();
    const stops = [input, ...document.querySelectorAll("#ask button, #caps button, #do button")].filter((b) => b.offsetParent), at = stops.indexOf(document.activeElement);
    const to = stops[(at + (e.shiftKey ? stops.length - 1 : 1)) % stops.length];
    to.focus();
    if (to.parentNode === caps) to.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  else if (onButton && bare && (e.key.length === 1 || e.key === "Backspace")) input.focus(); // typing goes on in the field
});

const rowOf = (e) => +(e.target.closest?.("[role=option]")?.dataset.i ?? -1);
// Rows that appear under a resting pointer must not take the selection: only a real move counts.
addEventListener("mousemove", (e) => {
  const moved = mouse && (e.screenX !== mouse.x || e.screenY !== mouse.y), i = rowOf(e);
  mouse = { x: e.screenX, y: e.screenY };
  if (moved && i >= 0 && i !== sel) { hush(); select(i, false); }
});
html.addEventListener("mouseleave", () => { mouse = null; });
sheet.addEventListener("mousedown", (e) => { if (e.target !== input) e.preventDefault(); });   // the field keeps the focus
list.addEventListener("click", (e) => { const i = rowOf(e); if (i >= 0) run(i); });
caps.addEventListener("wheel", (e) => { if (caps.scrollWidth > caps.clientWidth) { e.preventDefault(); caps.scrollLeft += e.deltaY || e.deltaX; } }, { passive: false });
addEventListener("contextmenu", (e) => { if (e.target !== input) e.preventDefault(); });

// ---------- opening and closing ----------
function opened(o) {
  if (o?.view !== "search") {
    pop.hide();
    after = null; busy = false; mouse = null; clearTimeout(timer); clearTimeout(rest);
    closedAt = performance.now();
    return;
  }
  opening++; mouse = null; busy = false; appList = null;
  freshen();                                         // this may be another screen than the last time
  // Closed a moment ago, perhaps by mistake: the question is still there, and typing replaces it.
  if (performance.now() - closedAt < KEEP_MS) ask(); else clear();
  input.focus(); input.select();
  pop.show(o);
}

paint();
// Another icon style or pack, or another screen: the same rows, new pictures.
function freshen() { fitIcons(); for (const i of list.querySelectorAll("img[data-icon]")) { const url = iconUrl(i.dataset.icon, sharp(+i.dataset.css)); if (i.src !== url) i.src = url; } }
listen("settings-changed", freshen);
listen("look-changed", freshen); // tinted icons follow the colour of the wallpaper
const hearing = listen("search-open", (o) => { if (o?.view) heard = true; opened(o); });
if (live) {
  // Opened before this page could hear it: ask once, and once more with the first focus.
  const missed = async () => {
    if (heard || pop.open) return;
    const o = await invoke("search_current").catch(() => null);
    if (o?.view && !heard && !pop.open) opened(o);
  };
  hearing.then(missed); addEventListener("focus", () => setTimeout(missed, 250), { once: true });
} else mockGlass(sheet).then((glass) => opened({ view: "search", glass, room: innerHeight - 50 }));

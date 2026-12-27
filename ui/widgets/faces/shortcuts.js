// Shortcuts: apps, folders and what Mac_into_pc itself can do, one click away.
import { call, iconUrl, sharp } from "../../bridge.js";
import { followIcon, folderIcon, learn } from "../../finder/folders.js";
import { data, el, ic, setText, tiled } from "../kit.js";
import { plain, single, walk } from "./files.js";
import { drawing, hash } from "./photos.js";

const COUNT = { s: 1, m: 4, l: 8 }, ICON = { s: 44, m: 36, l: 40 }, DONE = 1000, TOLD = 6000, MOST = 40;

// ---------- what Mac_into_pc can do ----------
/** target -> { name, sign, color, does: [command, args], fails, is? }. `is`: whether it is on now, null when that is not known; the opposite is sent as
 *  `value`. `off`: not there with these settings. Nothing here ends, stops or locks the PC: those belong to the control panel, which asks first. */
const set = (name, is, rest) => ({ ...rest, is, does: ["set_control", { name }] });
const ACTIONS = {
  launchpad: { name: "Launchpad", sign: "apps", color: "#5b54e0", does: ["open_window", { name: "launchpad" }], fails: "Launchpad could not open." },
  spotlight: { name: "Spotlight", sign: "search", color: "#0a74e6", does: ["open_window", { name: "search" }], fails: "Spotlight could not open." },
  mission: { name: "Mission Control", sign: "windows", color: "#8a45cf", does: ["mission_open"], fails: "Mission Control could not open.", off: (s) => s.mission === false },
  desktop: { name: "Show Desktop", sign: "desktop", color: "#0b7f92", does: ["show_desktop"], fails: "The windows did not step aside." },
  screenshot: { name: "Screenshot", sign: "crop", color: "#d13372", does: ["shot_begin", { mode: "bar", copy: false }], fails: "The screenshot did not start." },
  dark: set("dark", (s) => s.dark_mode, { name: "Dark Mode", sign: "darkmode", color: "#4a5a86", fails: "Dark Mode could not be changed." }),
  mute: set("muted", (s) => s.volume?.muted, { name: "Mute", sign: "mute", color: "#cf3434", fails: "The sound could not be changed." }),
  awake: set("awake", (s) => s.keep_awake, { name: "Keep Awake", sign: "cup", color: "#a65a0a", fails: "Keep Awake could not be changed." }),
  play: { name: "Play or Pause", sign: "play", color: "#26803f", does: ["set_control", { name: "media", value: "playpause" }], fails: "There is nothing to play." },
  saver: { name: "Screen Saver", sign: "sparkle", color: "#3a6ea8", does: ["saver_begin"], fails: "The screen saver did not start." },
  settings: { name: "Mac_into_pc Settings", sign: "settings", color: "#696b75", does: ["open_window", { name: "settings" }], fails: "Settings could not open." },
};
const actionOf = (v) => v.kind === "action" && Object.hasOwn(ACTIONS, v.target) ? ACTIONS[v.target] : null;
// As the app knows them (folder_of in app/src/commands.rs). Pictures has no such name there: its own path is asked for.
const FOLDERS = [["Home", "shell:Profile", "home"], ["Desktop", "shell:Desktop", "desktop"], ["Documents", "shell:Personal", "documents"], ["Downloads", "shell:Downloads", "downloads"], ["Pictures", "shell:My Pictures", "pictures"], ["Applications", "shell:AppsFolder", "apps"]];
learn({ favourites: FOLDERS.map(([, path, sign]) => ({ path, sign })), cloud: [], drives: [] });
const action = (target) => ({ name: ACTIONS[target].name, kind: "action", target }), folder = (i, target = FOLDERS[i][1]) => ({ name: FOLDERS[i][0], kind: "folder", target });

// ---------- looking one up ----------
const fold = (s) => String(s).normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();
/** 0: the name begins like this, 1: a word in it does, 2: the first letters of its words, 3: anywhere, 4: each word that was typed begins
 *  a word in it, in any order, 5: not at all. */
function rank(name, q) {
  const n = fold(name); if (n.startsWith(q)) return 0; if (n.includes(" " + q)) return 1;
  return n.split(" ").map((w) => w[0]).join("").startsWith(q) ? 2 : n.includes(q) ? 3 : q.split(" ").every((w) => ` ${n}`.includes(" " + w)) ? 4 : 5;
}
const sorter = new Intl.Collator("en", { numeric: true, sensitivity: "base" });
let pictures = "";
/** For the options: apps by name, folders and actions. Without words the actions and folders. */
async function find(words) {
  const q = fold(words ?? ""), blank = !String(words ?? "").trim(); if (!q && !blank) return [];
  if (!pictures) try { pictures = (await call("folder_places"))?.favourites?.find((p) => p.sign === "pictures")?.path ?? ""; } catch { /* the name that Windows knows does as well */ }
  const own = [...Object.keys(ACTIONS).filter((k) => !ACTIONS[k].off?.(data.settings)).map((k) => ({ note: "Action", value: action(k) })), ...FOLDERS.map((f, i) => ({ note: "Folder", value: folder(i, f[2] === "pictures" && pictures || undefined) }))].map((x) => ({ name: x.value.name, ...x }));
  if (blank) return own;
  let apps = [], broken = false; try { apps = await call("apps"); } catch { broken = true; }
  const all = [...own, ...(Array.isArray(apps) ? apps : []).filter((a) => a?.name && a.target).map(({ name, target }) => ({ name, note: "App", value: { name, kind: "app", target } }))];
  const hits = all.map((x) => [rank(x.name, q), x]).filter(([r]) => r < 5).sort((a, b) => a[0] - b[0] || sorter.compare(a[1].name, b[1].name)).slice(0, MOST).map(([, x]) => x);
  if (broken && !hits.length) throw "The apps could not be looked up. Try again."; return hits;
}

// ---------- pictures and their colour ----------
const PLACE = () => drawing(64, 64, '<defs><linearGradient id="f" x2="0" y2="1"><stop stop-color="#8fd3f9"/><stop offset="1" stop-color="#55b0ec"/></linearGradient></defs><path fill="#2f8bd3" d="M4 17a6 6 0 0 1 6-6h12.500a6 6 0 0 1 4.300 1.800l2 2.100a4 4 0 0 0 2.900 1.100H54a6 6 0 0 1 6 6v20H4z"/><rect x="4" y="22" width="56" height="33" rx="6" fill="url(#f)"/><path d="M4.600 28a5.500 5.500 0 0 1 5.500-5.400h43.800a5.500 5.500 0 0 1 5.500 5.400" fill="none" stroke="#fff" stroke-opacity=".6"/>');
/** Where no icon comes: the first letter on a colour. The letter goes in as a number, so that no name can write into the drawing. */
const letter = (name) => drawing(64, 64, `<rect x="4" y="4" width="56" height="56" rx="13" fill="hsl(${hash(name) % 360} 42% 38%)"/><text x="32" y="43" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="30" font-weight="600" fill="#fff">&#${(/[\p{L}\p{N}]/u.exec(name)?.[0] ?? "?").toUpperCase().codePointAt(0)};</text>`);
const FIELD = 24, PARTS = 24, tones = new Map(); let pen = null;   // tones: address of a picture without its size -> what tone() said, so that a card built anew has its colour at once
const hueOf = (r, g, b, max, c) => ((max === r ? (g - b) / c : max === g ? (b - r) / c + 2 : (r - g) / c + 4) * 60 + 360) % 360;
/** The colour that most of a picture has: [hue, strength 0 to 1]. pixels: r, g, b, a, one after the other. White, grey and black say nothing. */
export function tone(pixels) {
  const heap = Array.from({ length: PARTS }, () => [0, 0, 0]); let n = 0, sum = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue; const [r, g, b] = [pixels[i], pixels[i + 1], pixels[i + 2]], max = Math.max(r, g, b), c = max - Math.min(r, g, b); n++; if (c < 16) continue;
    const h = hueOf(r, g, b, max, c), p = heap[Math.floor(h / 360 * PARTS) % PARTS], a = h * Math.PI / 180, w = c / 255; sum += w; p[0] += w; p[1] += w * Math.cos(a); p[2] += w * Math.sin(a);
  }
  if (!n || sum / n < .04) return [0, 0];
  const near = (i) => [heap[(i + PARTS - 1) % PARTS], heap[i], heap[(i + 1) % PARTS]], mass = heap.map((_, i) => near(i).reduce((s, p) => s + p[0], 0)), best = near(mass.indexOf(Math.max(...mass)));
  const [x, y] = [1, 2].map((k) => best.reduce((s, p) => s + p[k], 0)); return [Math.round((Math.atan2(y, x) * 180 / Math.PI + 360) % 360), Math.round(Math.min(1, sum / n * 2.5) * 100) / 100];
}
const keyOf = (src) => src.replace(/([?&]size=)\d+/, "$1");
function toneOf(img, key) {
  try { pen ??= el("canvas", { width: FIELD, height: FIELD }).getContext("2d", { willReadFrequently: true }); pen.clearRect(0, 0, FIELD, FIELD); pen.drawImage(img, 0, 0, FIELD, FIELD); const t = tone(pen.getImageData(0, 0, FIELD, FIELD).data); if (tones.size > 200) tones.clear(); tones.set(key, t); return t; }
  catch { return [0, 0]; }   // not to be read: a grey ground
}
const hex = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
const ground = (n, t) => { n.style.setProperty("--h", t[0]); n.style.setProperty("--s", t[1]); n.classList.add("toned"); };

const START = [action("launchpad"), action("spotlight"), action("screenshot"), folder(3)], SHOWN = [...START, action("dark"), action("mission"), folder(2), action("play")];
const ADD = "Add a Shortcut";

export const shortcuts = {
  kind: "shortcuts", name: "Shortcuts", says: "Apps, folders and actions, one click away.", sizes: ["s", "m", "l"],
  options: [{ key: "items", type: "picks", label: "Shortcuts", count: (size) => COUNT[size] ?? 1, find, hint: "An app, a folder, or an action like Dark Mode or Screenshot." }], start: { items: START },
  make(ctx) {
    const { size, preview } = ctx, count = COUNT[size], given = preview ? SHOWN : Array.isArray(ctx.opt.items) ? ctx.opt.items : [];
    const items = given.filter((v) => v && typeof v.name === "string" && v.name.trim() && typeof v.target === "string" && v.target && (v.kind === "action" ? actionOf(v) : v.kind === "app" || v.kind === "folder")).slice(0, count);
    const box = el("div", { class: "wq-tiles", role: "group", "aria-label": "Shortcuts" }), said = el("span", { class: "sr", role: "status" }), timers = new Map(), redress = [], restate = []; let over = false;
    /** Once, later, for one tile. */
    const later = (n, ms, fn) => { clearTimeout(timers.get(n)); timers.set(n, setTimeout(() => { timers.delete(n); fn(); }, ms)); };
    const why = (v, a) => a?.fails ?? `\u201c${plain(v.name).slice(0, 60)}\u201d could not be opened.`;

    function picture(v, n) {
      const a = actionOf(v), side = ICON[size]; if (a) { ground(n, tone([...hex(a.color), 255])); const chip = el("span", { class: "wq-chip" }, ic(a.sign)); chip.style.setProperty("--chip", a.color); return chip; }
      const im = el("img", { alt: "", draggable: "false", crossorigin: "anonymous" }), spare = () => v.kind === "folder" ? PLACE() : letter(plain(v.name));
      // The tile of an app is as large as the square of an action, which fills nine tenths of its place. A letter is drawn with less air.
      im.onload = () => { if (v.kind === "app" && im.src !== spare()) tiled(im, side * .9); else im.removeAttribute("style"); ground(n, toneOf(im, keyOf(im.dataset.src))); };
      im.onerror = () => { const src = im.dataset.src, s = spare(); if (im.src === s) return; followIcon(im, () => !over && im.isConnected && im.dataset.src === src, true); im.src = s; };
      // The address changes with the icon style of the settings.
      const dress = () => { const src = preview ? spare() : v.kind === "folder" ? folderIcon({ path: v.target, name: v.name }, side) : iconUrl(v.target, sharp(side * .9 * 128 / 103)); if (im.dataset.src === src) return; im.dataset.src = src; const known = tones.get(keyOf(src)); if (known) ground(n, known); im.src = src; };
      dress(); if (!preview) redress.push(dress); return im;
    }
    function tile(v) {
      const a = actionOf(v), name = plain(a?.name ?? v.name), state = a?.is ? el("span", { class: "wq-state" }) : null, n = el("button", { class: "wq-tile", type: "button", title: name });
      const now = () => ctx.data.status ? a.is(ctx.data.status) : null;
      n.append(el("span", { class: "wq-pic", "aria-hidden": "true" }, picture(v, n), el("span", { class: "wq-done" }, ic("check"))), el("span", { class: "wq-words" }, el("bdi", { class: "wq-name" }, name), ...(state ? [state] : [])));
      if (state) restate.push(() => { const on = preview ? false : now(); state.hidden = on == null; setText(state, on ? "On" : "Off"); if (on == null) n.removeAttribute("aria-pressed"); else n.setAttribute("aria-pressed", !!on); });
      n.addEventListener("click", single(async () => {
        n.classList.remove("done"); n.classList.add("held"); setText(said, "");
        const [command, args] = a ? a.does : ["launch", { target: v.target }], ok = await ctx.act(why(v, a), command, a?.is ? { ...args, value: !now() } : args);
        n.classList.remove("held"); if (over || !ok) return;
        n.classList.add("done"); setText(said, `${name}: done`); later(n, DONE, () => { n.classList.remove("done"); setText(said, ""); });
      }));
      return n;
    }
    /** An empty place. The options are opened by whoever shows the card; where they cannot be opened from here it says how. */
    function blank() {
      const words = el("span", { class: "wq-words", "aria-live": "polite" }, ADD), how = ctx.side ? "Shortcuts are chosen in a widget on the desktop." : "Right-click, then choose Edit \u201cShortcuts\u201d\u2026", n = el("button", { class: "wq-tile wq-add", type: "button" }, el("span", { class: "wq-pic", "aria-hidden": "true" }, ic("plus")), words);
      n.addEventListener("click", () => { if (ctx.options) return ctx.options(); setText(words, how); n.classList.add("told"); later(n, TOLD, () => { setText(words, ADD); n.classList.remove("told"); }); });
      return n;
    }

    for (let i = 0; i < count; i++) box.append(items[i] ? tile(items[i]) : blank());
    walk(box, size === "s" ? 1 : 2);
    if (preview) { for (const f of restate) f(); return { node: box }; }
    ctx.on("settings", () => { for (const f of redress) f(); }); ctx.on("status", () => { for (const f of restate) f(); });
    return { node: [box, said], stop() { over = true; for (const t of timers.values()) clearTimeout(t); timers.clear(); for (const im of box.querySelectorAll("img")) im.onload = im.onerror = null; } };
  },
};

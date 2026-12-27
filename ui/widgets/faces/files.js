// Files: those used last, or the newest of one folder. A click opens one, the space bar shows it in Quick Look.
import { live, call, iconUrl, sharp, thumbUrl } from "../../bridge.js";
import { followIcon, folderIcon } from "../../finder/folders.js";
import { cutMiddle, nameLines, parentOf } from "../../finder/select.js";
import { el, ic, setText } from "../kit.js";
import { figures } from "./clock.js";
import { calm, drawing, hash } from "./photos.js";

const RECENTS = "mac_into_pc:recents", COUNT = { m: 4, l: 7 }, ICON = { m: 52, l: 28 }, WIDE = { m: 70, l: 258 }, EVERY = 5 * 60_000 - 5000, DOUBLE = 500, DAY = 864e5;

// ---------- shared with Shortcuts ----------
/** One start for a click, also for a double one and for the second that comes while the first is on its way. */
export function single(fn) {
  let busy = false, last = -DOUBLE;
  return async (e) => { const now = performance.now(); if (busy || e.detail > 1 || now - last < DOUBLE) return; busy = true; last = now; try { await fn(e); } finally { busy = false; } };
}
/** The arrows go from button to button, up and down by `cols`. At the ends the key is left to whoever shows the card. A key held down starts nothing again. */
export const walk = (box, cols) => box.addEventListener("keydown", (e) => {
  if (e.repeat && (e.key === "Enter" || e.key === " ")) return e.preventDefault();
  const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[e.key], all = [...box.querySelectorAll("button")], i = all.indexOf(document.activeElement), to = i < 0 || !by ? null : all[i + by];
  if (!to || e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return; e.preventDefault(); e.stopPropagation(); to.focus();
});
/** A name as one line, without the signs that would turn its letters around: they can hide what a file really is. */
export const plain = (s) => String(s ?? "").replace(/[\u202a-\u202e\u2066-\u2069\u200e\u200f]/g, "").replace(/[\t\n\v\f\r\u0085\u2028\u2029]+/g, " ");

// ---------- drawings: for the gallery, the samples, and where no icon comes ----------
const INK = { pdf: "#c2272d", docx: "#2b5fb4", xlsx: "#1b7a43", pptx: "#c04a20", dwg: "#9c2f6b", mp3: "#b8336a", zip: "#6b6f7a" };
/** A sheet with a folded corner and the ending on it. Only plain letters get into the drawing. */
const sheet = (path) => {
  const end = /\.([a-z0-9]{1,5})$/i.exec(path)?.[1] ?? "";
  return drawing(64, 64, `<defs><linearGradient id="p" x2="0" y2="1"><stop stop-color="#fff"/><stop offset="1" stop-color="#e9eaee"/></linearGradient></defs><path d="M17 3h20l13 13v41a4 4 0 0 1-4 4H17a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4z" fill="url(#p)" stroke="#000" stroke-opacity=".16"/><path d="M37 3l13 13h-9a4 4 0 0 1-4-4z" fill="#c9ccd4"/>
<g stroke="#b9bdc7" stroke-width="2.400" stroke-linecap="round"><path d="M20 24h23M20 30.500h23M20 37h14"/></g><text x="31.500" y="54" text-anchor="middle" font-family="Segoe UI, sans-serif" font-weight="700" font-size="${end.length > 4 ? 9 : 11}" fill="${INK[end.toLowerCase()] ?? "#5a5e69"}">${end.toUpperCase()}</text>`);
};
const LAND = [["#ffd8a8", "#e8876a", "#5b4a72", "#33405f"], ["#cfeaf7", "#7db4da", "#3c7d68", "#1f5548"], ["#f7dcea", "#b592c9", "#5d5a8c", "#34365e"]];
/** What a picture or a film may show. */
const view = (path, film) => { const [a, b, c, d] = LAND[hash(path) % LAND.length], [w, h] = film ? [96, 54] : [96, 72];
  return drawing(w, h, `<defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="${b}"/><stop offset=".8" stop-color="${a}"/></linearGradient></defs><path fill="url(#g)" d="M0 0h96v72H0z"/><circle cx="68" cy="${h * .34}" r="7" fill="#fff" opacity=".9"/><path fill="${c}" d="M0 ${h * .62}l22-16 20 14 18-12 36 20v40H0z"/><path fill="${d}" d="M0 ${h * .84}q30-16 54-4t42-6v40H0z"/>${film ? '<circle cx="48" cy="27" r="12" fill="#000" opacity=".55"/><path fill="#fff" d="M44.500 20.500v13l10-6.500z"/>' : ""}`); };
const seen = (e) => (e.kind === "image" || e.kind === "video") && !e.online_only;

const at = (name, kind, type_name, place, stamp) => ({ path: `C:\\Sample\\${place}\\${name}`, name, kind, type_name, is_dir: false, modified: stamp / 1000, created: 0 });
const SAMPLE = [at("Lease Draft.pdf", "pdf", "PDF document", "Documents", 9), at("Site Photo.jpg", "image", "JPEG image", "Pictures", 8), at("Budget 2027.xlsx", "sheet", "Excel workbook", "Documents", 7), at("Walkthrough.mp4", "video", "MPEG-4 film", "Videos", 6),
  at("Ground Floor.dwg", "other", "Drawing", "Projects", 5), at("Meeting Notes.docx", "text", "Word document", "Documents", 4), at("Invoice 0117.pdf", "pdf", "PDF document", "Downloads", 3)];

// ---------- words ----------
/** "10:42 AM", "Yesterday", "12 December", "12 December 2025" */
export function when(seconds, now, h24) {
  if (!seconds) return "";
  const d = new Date(seconds * 1000), day = (x) => Date.UTC(x.getFullYear(), x.getMonth(), x.getDate()), n = (day(now) - day(d)) / DAY;
  return n === 0 ? figures(d.getHours(), d.getMinutes(), h24).join(" ").trim() : n === 1 ? "Yesterday" : `${d.getDate()} ${d.toLocaleDateString("en-US", { month: "long" })}${d.getFullYear() === now.getFullYear() ? "" : " " + d.getFullYear()}`;
}
/** Whichever is later: what was copied or downloaded into a folder just now may have been changed years ago. */
const stamp = (e) => Math.max(e.modified || 0, e.created || 0);
const tail = (path) => path.replace(/\\+$/, "").split("\\").pop() || path;
let pen = null, family = "";
const measure = (size) => (s) => { pen ??= document.createElement("canvas").getContext("2d"); pen.font = font(size); return pen.measureText(s).width; };
const font = (size) => `500 ${size}px ${family ||= getComputedStyle(document.documentElement).getPropertyValue("--font")}`;

export const files = {
  kind: "files", name: "Files", says: "The files you used last, or those of one folder.", sizes: ["m", "l"],
  options: [{ key: "folder", label: "Folder", type: "folder", none: "Recents" }], start: { folder: null },
  make(ctx) {
    const { size, preview } = ctx, count = COUNT[size], path = ctx.opt.folder || RECENTS, recent = path === RECENTS, type = size === "l" ? 13 : 11;
    const title = el("b", { class: "wf-title", dir: "auto" }), oops = el("span", { class: "wf-oops", role: "status" }), box = el("div", { class: "wf-list", role: "group", "aria-label": "Files" }), none = el("p", { class: "wf-none", hidden: true }), rows = new Map();   // path -> row
    let over = false, list = null, asked = 0, asking = false, late = false, now = new Date(), turn = "";
    setText(title, recent ? "Recents" : plain(tail(path)));

    // ---------- one file ----------
    const open = (r) => single(async () => { if (!await ctx.act(`\u201c${short(r.e)}\u201d could not be opened.`, "launch", { target: r.e.path })) ask(); });
    const look = async (r) => { if (!await ctx.act(`\u201c${short(r.e)}\u201d cannot be shown.`, "quicklook", { path: r.e.path })) ask(); };
    const short = (e) => cutMiddle(plain(e.name), 220, measure(13));
    function make(e) {
      const pic = el("span", { class: "wf-pic", "aria-hidden": "true" }), name = el("bdi", { class: "wf-name" }), more = el("span", { class: "wf-more" }), r = { e, pic, name, more, key: "", im: null };
      r.node = el("button", { class: "wf-file", type: "button", onclick: open(r) }, pic, el("span", { class: "wf-words" }, name, ...(size === "l" ? [more] : [])));
      r.node.addEventListener("keydown", (k) => { if (k.key !== " " || k.ctrlKey || k.altKey) return; k.preventDefault(); if (!k.repeat) look(r); });
      return r;
    }
    /** What it shows itself, else its icon, else a plain sheet. The old picture stays until the new one is there. */
    function picture(r) {
      const { e } = r, key = [e.modified, e.kind, turn].join("|"); if (key === r.key) return; r.key = key; hush(r);
      const own = preview || !live, side = ICON[size], icon = e.is_dir && !preview ? folderIcon(e, side) : own ? sheet(e.path) : iconUrl(e.path, sharp(side)), film = e.kind === "video";
      const urls = [...(seen(e) ? [own ? view(e.path, film) : `${thumbUrl(e.path, sharp(side))}&v=${e.modified}`] : []), icon, sheet(e.path)], im = r.im = el("img", { alt: "", draggable: "false" }); let i = 0;
      im.onload = () => { if (im.parentNode !== r.pic) { r.pic.replaceChildren(im); r.pic.classList.toggle("photo", seen(e) && i === 0); followIcon(im); } };
      im.onerror = () => { if (++i < urls.length) im.src = urls[i]; }; im.src = urls[0];
    }
    const hush = (r) => { if (!r.im) return; r.im.onload = r.im.onerror = null; if (r.im.parentNode !== r.pic) r.im.src = ""; r.im = null; };
    function words(r) {
      const { e } = r, name = plain(e.name), more = recent ? tail(parentOf(e.path)) : when(stamp(e), now, ctx.data.settings.clock24);
      if (r.said !== name) { r.said = name; const l = size === "l" ? [cutMiddle(name, WIDE.l, measure(type))] : nameLines(name, WIDE.m, measure(type)); r.name.replaceChildren(l[0], ...(l[1] ? [el("br"), l[1]] : [])); r.node.title = name; }
      setText(r.more, more); r.node.setAttribute("aria-label", [name, e.type_name, more].filter(Boolean).join(", "));
    }

    // ---------- all of them ----------
    /** What is there stays as it is; only what is new, gone or elsewhere is touched. */
    function draw() {
      const had = document.activeElement, held = box.contains(had) ? [...box.children].indexOf(had) : -1, first = !rows.size, want = new Set(list.map((e) => e.path));
      for (const [p, r] of rows) if (!want.has(p)) { hush(r); r.node.remove(); rows.delete(p); }
      let next = box.firstChild;
      for (const e of list) {
        let r = rows.get(e.path); const fresh = !r; if (fresh) rows.set(e.path, r = make(e)); r.e = e; words(r); picture(r);
        if (r.node === next) next = next.nextSibling; else box.insertBefore(r.node, next);
        if (fresh && !first && !preview && !matchMedia("(prefers-reduced-motion: reduce)").matches) r.node.animate({ opacity: [0, 1] }, { duration: 160, easing: "ease-out" });
      }
      if (held >= 0 && document.activeElement !== had) (had.isConnected ? had : box.children[Math.min(held, box.children.length - 1)])?.focus({ preventScroll: true });
      box.hidden = !list.length; if (!list.length) empty("No Files Yet"); else none.hidden = true;
    }
    function empty(text) { if (none.hidden || none.lastChild?.textContent !== text) none.replaceChildren(ic(recent ? "clock" : "folder"), el("span", {}, text)); none.hidden = false; }
    async function ask() {
      if (over) return; if (asking) { late = true; return; } asking = true; asked = Date.now(); let a = null, why = "";
      try { a = await call("folder_list", { path, hidden: false }); } catch (e) { why = typeof e === "string" ? e : ""; }
      asking = false; if (over) return; if (late) { late = false; return ask(); }
      if (!Array.isArray(a?.items)) {
        const text = "This folder cannot be read."; if (!list) return empty(why && why.length < 91 ? why : text);
        setText(oops, text); oops.title = why || text; return;
      }
      setText(oops, ""); oops.removeAttribute("title"); if (a.name) setText(title, plain(a.name));
      const all = a.items.filter((e) => e?.path && e.name); if (!recent) all.sort((x, y) => stamp(y) - stamp(x)); list = all.slice(0, count); draw();
    }

    walk(box, size === "l" ? 1 : count);
    const node = [el("div", { class: "wf-head" }, el("span", { class: "wf-sign" }, ic(recent ? "clock" : "folder")), title, oops), box, none];
    if (preview) { list = SAMPLE.slice(0, count); draw(); return { node }; }
    ctx.on("settings", () => { const t = live ? iconUrl("") : "", other = t !== turn; turn = t; if (list) for (const r of rows.values()) { words(r); if (other) picture(r); } });
    ctx.on("seen", (yes) => { if (yes && asked && !asking) ask(); });
    ctx.every("minute", (d) => { now = d; if (Math.abs(d - asked) >= EVERY) ask(); for (const r of rows.values()) words(r); });
    // Measured with the letters of another font the cuts would be wrong.
    if (!document.fonts.check(font(type))) document.fonts.load(font(type)).then(() => { if (!over) for (const r of rows.values()) { r.said = null; words(r); } }, () => {});
    return { node, stop() { over = true; for (const r of rows.values()) hush(r); calm(box); } };
  },
};

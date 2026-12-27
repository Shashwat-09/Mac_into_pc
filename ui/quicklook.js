// File names and file text come from outside: they only ever go in through textContent.
import { call, on, drawn, iconUrl, sharp, thumbUrl, fileUrl, keepDressing } from "./bridge.js";
import { glyph, paint } from "./icons.js";
import "./window.js";

const $ = (id) => document.getElementById(id);
const stage = $("stage");
let now = null, turn = 0, undo = null;
let parked = null;   // the file that comes back when the window could not close

const el = (tag, cls = "", text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
const icon = (name, cls = "") => { const e = el("i", "ic " + cls, glyph(name)); e.setAttribute("aria-hidden", "true"); return e; };

// ---------- words ----------
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const day = (s) => { const d = new Date(s * 1000); return `${d.getDate()} ${MONTHS[d.getMonth()]} ${d.getFullYear()}, ${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`; };
const clock = (s) => { s = Math.floor(s || 0); const two = (n) => String(n).padStart(2, "0"), h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60; return h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`; };
function size(b) {
  if (b < 1024) return b === 1 ? "1 byte" : `${b} bytes`;
  let v = b, u = -1;
  do { v /= 1024; u++; } while (Math.round(v) >= 1024 && u < 3);
  return `${v < 9.95 ? v.toFixed(1) : Math.round(v)} ${["KB", "MB", "GB", "TB"][u]}`;
}
const inside = (n) => n > 10000 ? "More than 10,000" : n.toLocaleString("en-US");   // counting stops there
const count = (n, one) => `${n.toLocaleString("en-US")} ${one}${n === 1 ? "" : "s"}`;
const ext = (name) => /[^.]\.([^.\s]{1,10})$/.exec(name)?.[1].toLowerCase() ?? "";
/** Label and value, line by line; empty values are left out. */
function facts(lines) {
  const list = el("dl", "facts");
  for (const [name, value] of lines) if (value != null) { const d = el("div"); d.append(el("dt", "", name), typeof value === "string" ? el("dd", "", value) : value); list.append(d); }
  return list;
}

// ---------- one view per kind ----------
const views = {
  image(p, fail) {
    const view = el("div", "view"), img = el("img");
    img.alt = p.name; img.hidden = true; img.draggable = false;
    img.onerror = () => fail("This picture cannot be shown here.");
    img.onload = () => { if (img.isConnected) undo = zoomable(view, img); };
    view.append(img); stage.append(view);
    img.src = fileUrl(Date.now());
  },
  video(p, fail) {
    const v = el("video");
    v.controls = v.muted = v.autoplay = v.playsInline = true;
    v.setAttribute("aria-label", p.name);
    v.onerror = () => fail("This video cannot be played here.");
    v.onloadedmetadata = () => { if (!v.videoWidth) v.onerror(); };   // sound only: Windows lacks the codec for the picture
    stage.append(v);
    v.src = fileUrl(Date.now());
  },
  audio(p, fail) {
    const a = el("audio"), cover = el("div", "cover"), img = el("img");
    cover.append(icon("music"), img);
    img.alt = ""; img.draggable = false;
    img.onerror = () => img.remove();   // no picture of its own: the note stays
    img.src = thumbUrl(p.path, 512);
    a.onerror = () => fail("This sound cannot be played here.");
    card(cover, el("h2", "", p.name), el("p", "quiet", size(p.size)), player(a), a);
    a.src = fileUrl(Date.now());
  },
  pdf(p, fail) {
    if (!p.size) return fail("This PDF is empty.");
    const f = el("iframe"), late = setTimeout(() => fail("This PDF cannot be shown here."), 10000);
    f.title = p.name;
    f.onload = () => { clearTimeout(late); window.focus(); };   // the viewer must not keep the keyboard after loading either
    undo = () => clearTimeout(late);
    f.src = fileUrl(Date.now()) + "#toolbar=0";  // its fields could not keep the keyboard, see the blur listener below
    stage.append(f);
  },
  text(p, fail) {
    if (p.text == null) return fail("This file cannot be read.");
    if (!p.text) return fail("This file is empty.");
    const pane = el("div", "pane"), kind = ext(p.name);
    pane.tabIndex = 0; pane.setAttribute("role", "region"); pane.setAttribute("aria-label", "File text");
    const cut = p.size > 200 * 1024;
    if (kind === "csv" || kind === "tsv") pane.append(...table(p.text, kind, cut));
    else { pane.append(el("pre", "", p.text)); if (cut) pane.append(el("p", "more quiet", "This is the first 200 KB. Open the file to see the rest.")); }
    stage.append(pane);
  },
  folder(p) {
    const n = turn, sum = el("dd");
    const few = p.children != null && p.children < LIST;
    card(art(p, "folder"), el("h2", "", p.name), facts([["Kind", "Folder"], ["Items", p.children == null ? null : inside(p.children)], ["Size", few ? sum : null], ["Changed", p.modified ? day(p.modified) : null]])).classList.add("about");
    // The app does not add up folders, so this is honest about what it counted.
    if (few) call("folder_items", { path: p.path, limit: LIST }).then((items) => {
      if (n !== turn) return;
      const bytes = size(items.reduce((a, i) => a + i.size, 0));
      sum.textContent = items.some((i) => i.is_dir) ? `${bytes} without inner folders` : bytes;
    }).catch(() => sum.parentElement?.remove());
  },
  other(p) {
    const x = ext(p.name);
    card(art(p, "file"), el("h2", "", p.name), facts([["Kind", x ? `${x.toUpperCase()} file` : "File"], ["Size", size(p.size)], ["Changed", p.modified ? day(p.modified) : null]])).classList.add("about");
  },
};

function card(...parts) { const c = el("div", "card"); c.append(...parts); stage.append(c); return c; }
function art(p, name) {
  const img = el("img", "art"); img.alt = ""; img.draggable = false;
  img.onerror = () => img.replaceWith(icon(name, "glyph"));
  img.src = iconUrl(p.path, sharp(matchMedia("(max-width: 560px)").matches ? 128 : 200)); // as large as .art in quicklook.css
  return img;
}

/** Play, how far it is, a slider, how long it is. The audio element tells the time, so nothing runs while it is silent. */
function player(a) {
  const box = el("div", "player"), play = el("button", "round"), sign = icon("play"), seek = el("div", "seek"), slider = el("div", "slider"), range = el("input");
  const past = el("span", "time"), whole = el("span", "time");   // beside the slider
  range.type = "range"; range.min = 0; range.max = 1; range.step = "any"; range.value = 0;
  range.setAttribute("aria-label", "Position");
  const draw = () => {
    const all = Number.isFinite(a.duration) ? a.duration : 0, at = a.currentTime;
    range.max = all || 1; range.value = at; range.disabled = !all;
    slider.style.setProperty("--p", `calc(10px + (100% - 20px) * ${all ? Math.min(1, at / all) : 0})`);
    range.setAttribute("aria-valuetext", `${clock(at)} of ${clock(all)}`);
    past.textContent = clock(at); whole.textContent = clock(all);
  };
  const state = () => { sign.textContent = glyph(a.paused ? "play" : "pause"); play.setAttribute("aria-label", a.paused ? "Play" : "Pause"); play.title = a.paused ? "Play" : "Pause"; };
  range.addEventListener("input", () => { a.currentTime = Number(range.value); draw(); });
  range.addEventListener("keydown", (e) => {
    const by = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5 }[e.key];
    if (by && tabbed) { e.preventDefault(); a.currentTime = Math.min(a.duration || 0, Math.max(0, a.currentTime + by)); draw(); }
  });
  play.addEventListener("click", () => { a.paused ? a.play().catch(() => {}) : a.pause(); });   // a sound that cannot be played reports it through onerror
  for (const t of ["timeupdate", "durationchange", "seeked"]) a.addEventListener(t, draw);
  for (const t of ["play", "pause", "ended"]) a.addEventListener(t, state);
  play.append(sign); slider.append(el("span", "line")); seek.append(slider, range); box.append(play, past, seek, whole);
  draw(); state();
  return box;
}

let turn90 = null;       // turns the picture that is shown a quarter to the left, never its file
// ---------- picture: wheel zooms at the pointer, drag pans, double click resets ----------
function zoomable(view, img) {
  let k = 1, x = 0, y = 0, fw = 0, fh = 0, from = null, turns = 0;
  const draw = () => {
    const [w, h] = turns % 2 ? [fh, fw] : [fw, fh], mx = Math.max(0, (w * k - view.clientWidth) / 2), my = Math.max(0, (h * k - view.clientHeight) / 2);
    x = Math.min(mx, Math.max(-mx, x)); y = Math.min(my, Math.max(-my, y));
    img.style.transform = `translate(${x}px, ${y}px) scale(${k}) rotate(${turns * -90}deg)`;
    img.style.setProperty("--k", k);
    view.classList.toggle("big", k > 1);
  };
  const fit = () => {
    const w = img.naturalWidth || 1, h = img.naturalHeight || 1, a = view.clientWidth / (turns % 2 ? h : w), b = view.clientHeight / (turns % 2 ? w : h);
    // The window has the shape of the picture but for a few px of its frame: no thin line of the ground beside it then.
    const s = Math.max(a, b) / Math.min(a, b) < 1.025 ? Math.max(a, b) : Math.min(a, b);
    fw = w * s; fh = h * s;
    img.style.width = fw + "px"; img.style.height = fh + "px";
    draw();
  };
  view.addEventListener("wheel", (e) => {
    e.preventDefault();
    const r = view.getBoundingClientRect(), px = e.clientX - r.left - r.width / 2, py = e.clientY - r.top - r.height / 2;
    const next = Math.min(8, Math.max(1, k * Math.exp(-e.deltaY * (e.deltaMode ? .05 : .0018))));
    x = px - (px - x) * next / k; y = py - (py - y) * next / k; k = next;
    draw();
  }, { passive: false });
  view.addEventListener("pointerdown", (e) => { if (e.button || k === 1) return; from = { x: e.clientX - x, y: e.clientY - y }; view.setPointerCapture(e.pointerId); view.classList.add("drag"); });
  view.addEventListener("pointermove", (e) => { if (from) { x = e.clientX - from.x; y = e.clientY - from.y; draw(); } });
  for (const t of ["pointerup", "pointercancel"]) view.addEventListener(t, () => { from = null; view.classList.remove("drag"); });
  view.addEventListener("dblclick", () => { k = 1; x = y = 0; draw(); });
  const ro = new ResizeObserver(fit); ro.observe(view);
  img.hidden = false; fit();
  turn90 = () => { turns = (turns + 1) % 4; k = 1; x = y = 0; fit(); };
  return () => { turn90 = null; ro.disconnect(); };
}

// ---------- csv and tsv ----------
const MAX_ROWS = 200, MAX_COLS = 50;
/** The sign that is most often in the first line, not counting what stands in quotes. */
function separator(text) {
  const seen = { ",": 0, ";": 0, "\t": 0 };
  let quoted = false, last = "";
  for (const c of text.replace(/^[\r\n]+/, "")) {
    if (c === '"') quoted = !quoted && (!last || last in seen || last === '"');   // only at the start of a cell; "" is a quote inside one
    else if (!quoted && c === "\n") break;
    else if (!quoted && c in seen) seen[c]++;
    last = c;
  }
  return Object.keys(seen).reduce((a, b) => (seen[b] > seen[a] ? b : a));
}
function parse(text, kind) {
  const sep = kind === "tsv" ? "\t" : separator(text);
  const rows = []; let row = [], cell = "", quoted = false;
  const endCell = () => { row.push(cell); cell = ""; }, endRow = () => { endCell(); if (row.length > 1 || row[0]) rows.push(row); row = []; };
  for (let i = 0; i < text.length && rows.length <= MAX_ROWS + 1; i++) {   // one more than fits, to know that there is more
    const c = text[i];
    if (quoted) { if (c !== '"') cell += c; else if (text[i + 1] === '"') { cell += c; i++; } else quoted = false; }
    else if (c === '"' && !cell) quoted = true;
    else if (c === sep) endCell();
    else if (c === "\n") endRow();
    else if (c !== "\r") cell += c;
  }
  if (cell || row.length) endRow();
  return rows;
}
function table(text, kind, cut) {
  const all = parse(text, kind), rows = all.slice(0, MAX_ROWS + 1), wide = rows.reduce((m, r) => Math.max(m, r.length), 0), cols = Math.min(wide, MAX_COLS);
  const isNum = Array.from({ length: cols }, (_, c) => { const v = rows.slice(1).map((r) => r[c]?.trim()).filter(Boolean); return v.length > 0 && v.every((s) => /^[-+]?[\d.,\s]*\d%?$/.test(s)); });
  const t = el("table"), head = el("thead"), body = el("tbody");
  rows.forEach((r, n) => {
    const tr = el("tr");
    for (let c = 0; c < cols; c++) { const d = el(n ? "td" : "th", isNum[c] ? "right" : "", r[c] ?? ""); if (!n) d.scope = "col"; tr.append(d); }
    (n ? body : head).append(tr);
  });
  t.append(head, body);
  const left = [all.length > rows.length || cut ? `first ${count(rows.length - 1, "row")}` : "", wide > cols ? `first ${cols} columns` : ""].filter(Boolean).join(" and the ");
  return left ? [t, el("p", "more quiet", `These are the ${left}. Open the file to see the rest.`)] : [t];
}

// ---------- the folder around the file ----------
const LIST = 500;
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
const same = (a, b) => a.toLowerCase() === b.toLowerCase();
let around = [], dir = null, aim = null, asking = null, busy = null;   // aim: the file the user is on the way to; asking: { path } now being opened; busy: until the last call has ended
/** "C:\a\b.txt" gives "C:\a", "C:\b.txt" gives "C:\", a drive has nothing around it. */
function folderOf(path) {
  const p = path.replace(/[\\/]+$/, ""), i = p.lastIndexOf("\\");
  return i < 1 ? null : /^[a-z]:$/i.test(p.slice(0, i)) ? p.slice(0, i + 1) : p.slice(0, i);
}
const spot = () => { const path = aim ?? now?.path; return path ? around.findIndex((i) => same(i.path, path)) : -1; };
function arrows() {
  const i = spot(), had = document.activeElement;
  $("prev").disabled = i < 1; $("next").disabled = i < 0 || i === around.length - 1;
  if (had?.disabled) (had === $("prev") ? $("next") : $("prev")).focus();   // at the end the keyboard stays near
}
/** Folders first and by name, as Explorer shows them at first. */
async function lookAround(p) {
  const d = folderOf(p.path);
  if (d !== dir) { dir = d; around = []; }
  arrows();
  if (!d) return;
  try {
    const items = await call("folder_items", { path: d, limit: LIST });
    if (dir !== d || !now) return;
    if (!items.some((i) => same(i.path, now.path))) items.push(now);   // hidden, or beyond the newest 500
    around = items.sort((a, b) => b.is_dir - a.is_dir || names.compare(a.name, b.name));
  } catch { /* the buttons stay as they are */ }
  arrows();
}
/** One file is opened at a time. Meanwhile only the aim moves, and then the newest one goes out. */
async function go(by) {
  const next = around[spot() + by];
  if (!now || spot() < 0 || !next) return;
  aim = next.path;
  arrows();
  if (asking) return;
  const mine = asking = { path: null };
  while (asking === mine && aim && aim !== mine.path) {
    await busy;   // from before a close
    if (asking !== mine || !aim) break;
    await leaveFull();
    if (asking !== mine || !aim) break;
    mine.path = aim;
    const opening = call("quicklook", { path: aim });
    busy = opening.catch(() => {});
    try { await opening; }
    catch (err) {
      if (asking !== mine || aim !== mine.path) continue;   // closed, or already on the way to another file
      aim = null; arrows();
      if (now && err !== "Closed.") { tell(err, "That file could not be shown."); lookAround(now); }
    }
  }
  if (asking === mine) asking = null;
}
/** Nothing that is still on its way counts any more. */
const forget = () => { now = aim = asking = null; };

// ---------- showing a file ----------
function stop() {
  undo?.(); undo = null;
  for (const m of stage.querySelectorAll("video, audio")) { m.onerror = null; m.pause(); m.removeAttribute("src"); m.load(); }
  stage.replaceChildren();
  $("facts").hidden = true;
}
/** Long names lose their middle, so that the end and the kind can still be read. */
function title(name) {
  const all = [...new Intl.Segmenter().segment(name)].map((s) => s.segment), end = /[\u0590-\u08ff]/.test(name) || all.length < 24 ? 0 : 12;   // never split right-to-left names
  $("name").replaceChildren(el("span", "cut", all.slice(0, all.length - end).join("")), el("span", "", end ? all.slice(-end).join("") : ""));
  $("name").title = name;
  document.title = name || "Quick look";
}
function show(p) {
  const n = ++turn;
  stop(); hush();
  now = p; parked = null;
  if (!p || !asking?.path || !same(p.path, asking.path) || (aim && same(aim, p.path))) aim = null;   // it is here, or something else was opened
  title(p?.name ?? "");
  $("open").disabled = $("reveal").disabled = !p; $("rotate").hidden = !p || p.is_dir || p.kind !== "image";
  $("open").textContent = p?.opens_with ? `Open with ${p.opens_with}` : "Open";
  const fail = (words) => {
    if (n !== turn) return;
    stop();
    const b = el("button", "btn", "Open in Its App");
    b.addEventListener("click", open);
    card(icon(ICONS[p.kind] ?? "file", "glyph small"), el("p", "", words), b);
  };
  if (!p) { around = []; dir = null; arrows(); return card(el("p", "", "There is no file to show.")); }
  lookAround(p);
  const kind = p.is_dir ? "folder" : p.kind;
  (views[kind] ?? views.other)(p, fail);
  if (kind === "image") { $("facts").textContent = [p.width && p.height && `${p.width} \u00d7 ${p.height}`, size(p.size)].filter(Boolean).join(", "); $("facts").hidden = false; }
}
const ICONS = { image: "image", video: "video", audio: "music", pdf: "file", text: "file" };

/** The app hid the window (quicklook-changed with null): silence, nothing left on screen, nothing sent back. */
function putAway() {
  turn++; forget(); leaveFull(); parked = dir = null; around = [];
  stop(); hush(); title(""); arrows();
}

// ---------- doing ----------
let quietAgain = 0;
const hush = () => { clearTimeout(quietAgain); $("oops").textContent = ""; };
/** Why something did not work, under the buttons, for 6 s. Rust sends a plain sentence; anything else gets ours. */
function tell(err, words) {
  hush();
  $("oops").textContent = typeof err === "string" && err.trim() && err.length <= 90 ? err.trim() : words;
  quietAgain = setTimeout(hush, 6000);
}

async function open() {
  if (!now) return;
  try { await call("launch", { target: now.path }); } catch (err) { return tell(err, "Windows could not open this file."); }
  close();
}
async function close() {
  const p = parked = now ?? parked, n = ++turn;
  forget();
  leaveFull();
  stop();      // silence at once, and no old file when the window comes back
  try { await call("close_me"); } catch (err) { if (n === turn) { show(p); tell(err, "This window could not close."); } }  // unless a newer file came in
}
/** Tauri fills the screen with the window when the page asks for the full screen. Esc ends it, the next Esc closes. */
const leaveFull = async () => { if (document.fullscreenElement) try { await document.exitFullscreen(); } catch { /* it has ended already */ } };
async function full() {
  if (document.fullscreenElement) return leaveFull();
  try { await document.documentElement.requestFullscreen(); } catch (err) { tell(err, "This window could not fill the screen."); }
}
document.addEventListener("fullscreenchange", () => {
  const on = document.fullscreenElement === document.documentElement;
  $("full").setAttribute("aria-label", on ? "Leave full screen" : "Full screen");
  $("full").title = on ? "Leave Full Screen (Esc)" : "Full Screen";
});
function reveal() { if (now) call("reveal", { path: now.path }).catch((err) => tell(err, "Windows could not show this file in its folder.")); }
const mouseOff = (e) => { if (e.detail) e.currentTarget.blur(); };   // after a mouse click, Space closes again
$("open").addEventListener("click", (e) => { mouseOff(e); open(); });
$("reveal").addEventListener("click", (e) => { mouseOff(e); reveal(); });
$("rotate").addEventListener("click", (e) => { mouseOff(e); turn90?.(); });
$("close").addEventListener("click", close);
$("full").addEventListener("click", (e) => { mouseOff(e); full(); });
$("prev").addEventListener("click", (e) => { mouseOff(e); go(-1); });
$("next").addEventListener("click", (e) => { mouseOff(e); go(1); });

let tabbed = false;    // a control reached with Tab keeps its own Space and Enter
addEventListener("pointerdown", () => { tabbed = false; }, true);
addEventListener("keydown", (e) => {
  if (e.key === "Tab") { tabbed = true; return; }
  if (e.key === "Escape") { e.preventDefault(); return document.fullscreenElement ? leaveFull() : close(); }
  if (e.ctrlKey && !e.altKey && !e.shiftKey && e.code === "KeyL" && turn90) { e.preventDefault(); return turn90(); }
  if (e.ctrlKey || e.altKey || e.metaKey) return;
  const own = tabbed && document.activeElement?.matches("button, input, video");
  const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
  if (by) { if (!e.shiftKey && !(tabbed && document.activeElement?.matches("input, video, .pane"))) { e.preventDefault(); if (!e.repeat) go(by); } return; }
  if (e.key === " " && !own) { e.preventDefault(); e.stopPropagation(); if (!e.repeat) close(); }
  else if (e.key === "Enter" && !own) { e.preventDefault(); if (!e.repeat) open(); }
  else {
    const pane = stage.querySelector(".pane"), page = pane?.clientHeight * .9;
    const by = { ArrowDown: 40, ArrowUp: -40, PageDown: page, PageUp: -page, Home: -1e9, End: 1e9 }[e.key];
    if (pane && by && document.activeElement !== pane) { e.preventDefault(); pane.scrollBy(0, by); }
  }
}, true);

document.addEventListener("visibilitychange", () => { if (document.hidden) for (const m of stage.querySelectorAll("video, audio")) m.pause(); });

// A click in the PDF viewer hands it the keyboard, and then Space, Esc and Enter never reach this page.
// Take the focus back right after; the wheel scrolls whatever is under the pointer, so scrolling still works.
addEventListener("blur", () => setTimeout(() => {
  const f = document.activeElement;
  if (f?.tagName !== "IFRAME" || !stage.contains(f)) return;
  f.blur(); window.focus();
  if (document.activeElement === f) stage.focus({ preventScroll: true });
}, 0));

paint();
keepDressing();
await on("quicklook-changed", (p) => (p ? show(p) : putAway()));
const first = turn, p = await call("quicklook_current");
if (first === turn) show(p);     // a newer file may have come in while waiting
drawn();

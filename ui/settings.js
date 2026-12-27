// The settings window, built like System Settings on the Mac: a page for every sign at the side, pages inside pages with a way
// back, and a sheet on the first start. Pages: settings/pages.js, their controls: settings/controls.js.
import { call, dress, drawn as painted, live, on, wallUrl } from "./bridge.js";
import { paint } from "./icons.js";
import { el, setText } from "./panel/parts.js";
import "./window.js";
import { sideKeys } from "./sidekeys.js";
import { chip } from "./settings/art.js";
import { build, hush, kept, places, rest, say, showRest } from "./settings/controls.js";
import { face, light, marks, more, nameTag, news, OLD, PAGES, readAccount, way } from "./settings/pages.js";
import { welcome } from "./settings/welcome.js";
if (!live) await import("./settings/sample.js");

const $ = (id) => document.getElementById(id), root = document.documentElement, main = document.querySelector("main");
const FIRST = 1;   // the page that is open at first

// ---------- pages and the way between them ----------
const tabs = [], sheets = [];           // by the number of a page; pages inside others have no tab
const past = [], ahead = [];            // { i, top, seat }: page, how far down it was, and what had the keyboard
let open = 0, over = -1;                // over: the page that lies on it as a sheet
const number = (name) => PAGES.findIndex((p) => p.name.toLowerCase() === String(name).toLowerCase());
const owner = (i) => PAGES[i].inside ? number(PAGES[i].inside) : i;
const ask = (i) => { if (kept.all && !document.hidden) for (const name of PAGES[i].asks ?? []) news[name](); };
const refresh = () => { ask(open); if (over >= 0) ask(over); };

PAGES.forEach((p, i) => {
  build.page = i;
  sheets.push(el("section", { class: "page", id: "p" + i, ...(p.sheet ? {} : { role: "tabpanel", "aria-labelledby": "t" + owner(i) }) }, ...p.make()));
  if (p.inside) return;
  const words = p.user ? el("span", { class: "words" }, nameTag("cut name"), el("span", { class: "cut" }, "Windows Account")) : el("span", { class: "cut" }, p.name);
  tabs[i] = el("button", { class: "wrow" + (p.user ? " who" : p.gap ? " gap" : ""), role: "tab", id: "t" + i, "aria-controls": "p" + i, onclick: () => go(i) }, p.user ? face() : chip(p.sign, p.colour), words);
});
build.page = -1;   // rows made later come and go: the search does not know them
$("nav").append(...tabs.filter(Boolean));

function draw() {
  tabs.forEach((t, n) => { const on = n === owner(open); t.setAttribute("aria-selected", String(on)); t.tabIndex = on ? 0 : -1; });
  sheets.forEach((s, n) => { if (!PAGES[n].sheet) s.hidden = n !== open; });
  for (const b of $("hits").querySelectorAll("[data-page]")) +b.dataset.page === open ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current");
  tabs[owner(open)].scrollIntoView({ block: "nearest" });   // the list can be longer than the window
  setText($("title"), PAGES[open].name);
  $("back").disabled = !past.length; $("forward").disabled = !ahead.length;
}
/** Shadows and names that depend on how far down the page is. */
function moved() {
  const top = $("pages").scrollTop;
  main.classList.toggle("moved", top > 2);
  $("title").classList.toggle("quiet-now", !!PAGES[open].bare && top < 96);   // the card says it already
}
const here = () => ({ i: open, top: $("pages").scrollTop, seat: document.activeElement });
function turn(i, top = 0) {
  open = i;
  draw();
  $("pages").scrollTop = top;
  moved();
  refresh();
}
function go(i) {
  lift();
  if (PAGES[i].sheet) { go(owner(i)); return lay(i); }
  if (i === open) return;
  const inside = main.contains(document.activeElement);
  past.push(here()); if (past.length > 50) past.shift();
  ahead.length = 0;
  turn(i);
  if (inside) $("title").focus({ preventScroll: true });   // what had the keyboard is gone
}
function step(from, to) {
  if (!from.length || greets() || over >= 0) return;   // under a sheet the page stays
  to.push(here());
  const next = from.pop();
  turn(next.i, next.top);
  (next.seat?.isConnected && !next.seat.closest("[hidden]") && next.seat !== document.body ? next.seat : $("title")).focus({ preventScroll: true });
}
$("back").addEventListener("click", () => step(past, ahead));
$("forward").addEventListener("click", () => step(ahead, past));
sideKeys((d) => d < 0 ? step(past, ahead) : step(ahead, past));
$("pages").addEventListener("scroll", moved, { passive: true });
/** From a button: a sheet lies over the page the button is on. */
way.go = (name) => { const i = number(name); if (i < 0) return; if (PAGES[i].sheet) { lift(); lay(i); } else go(i); };

/** The page as a sheet over the open one, as for "Clock Options…". */
let lender = null;
const still = (yes) => { for (const n of [document.querySelector(".find"), $("side"), main]) n.inert = yes; };   // not the three buttons
function lay(i) {
  lender = document.activeElement;
  over = i;
  setText($("over-title"), PAGES[i].name);
  $("over-page").replaceChildren(sheets[i]);
  $("cover").hidden = false; still(true);
  $("over-page").scrollTop = 0;
  $("done").focus({ preventScroll: true });
  ask(i);
}
function lift() {
  if (over < 0) return;
  over = -1;
  $("cover").hidden = true; still(false);
  if (lender?.isConnected) lender.focus({ preventScroll: true });
}
$("done").addEventListener("click", lift);
$("cover").addEventListener("pointerdown", (e) => { if (e.target === $("cover")) lift(); });

$("nav").addEventListener("keydown", (e) => {
  const all = tabs.filter(Boolean), i = all.indexOf(document.activeElement), to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
  if (i < 0 || to === undefined) return;
  e.preventDefault();
  const t = all[(to + all.length) % all.length];
  go(tabs.indexOf(t)); t.focus();
});

// ---------- search at the side ----------
/** Opens the page and shows the row that was looked for. */
function lead({ page, node }) {
  go(page);
  const title = node.matches("h2");
  node.scrollIntoView({ block: title ? "start" : "center" });
  if (!title) {
    node.classList.remove("here"); void node.offsetWidth; node.classList.add("here");
    node.addEventListener("animationend", () => node.classList.remove("here"), { once: true });
  }
  const from = title ? node.nextElementSibling : node;
  const first = [...from?.querySelectorAll("[role=radio][tabindex='0'], button:not([role=radio]):not([tabindex='-1']), input") ?? []].find((n) => !n.disabled && n.getClientRects().length);
  first ? first.focus({ preventScroll: true }) : rest(node);
}
const whoSign = face("s");
function look() {
  const words = $("find").value.trim().toLowerCase().split(/\s+/).filter(Boolean), hits = $("hits"), rows = [];
  const has = (text, w) => text.includes(w) || text.replaceAll("-", "").includes(w), fits = (text, all = words) => all.every((w) => has(text, w));   // "wifi" is Wi-Fi too
  const starts = (text) => words.every((w) => ` ${text.toLowerCase()}`.includes(" " + w));   // "lock" means Lock Screen before clock
  /** What is left to find in a row when the name of its page is typed too: "wallpaper battery". */
  const left = (p) => { const more = words.filter((w) => !has(p.name.toLowerCase(), w)); return more.length ? more : words; };
  const score = (name) => 4 * name.toLowerCase().startsWith(words[0]) + 2 * starts(name) + fits(name.toLowerCase());   // found in the name comes before found in the line under it
  $("nav").hidden = !!words.length; hits.hidden = !words.length;
  let count = 0;
  const pages = PAGES.map((p, i) => [p, i]), typed = words.join(" ");
  const rank = ([p, i]) => {
    const names = build.known.filter((k) => k.page === i && !k.node.hidden).map((k) => k.name), own = ` ${p.name.toLowerCase()}`;
    return own === " " + typed ? 0 : names.some((n) => n.toLowerCase() === typed) ? 1 : starts(p.name) ? 2 : names.some((n) => starts(`${p.name} ${n}`)) ? 3 : words.some((w) => own.includes(" " + w)) ? 4 : 5;
  };
  if (words.length) pages.sort((a, b) => rank(a) - rank(b)).forEach(([p, i]) => {
    const inside = build.known.filter((k) => k.page === i && !k.node.hidden && fits(k.words, left(p))).sort((a, b) => score(b.name) - score(a.name));
    if (!inside.length && !fits(`${p.name} ${more[p.name] ?? ""}`.toLowerCase())) return;
    count += inside.length || 1;
    rows.push(el("button", { class: "wrow", "data-page": i, "aria-current": i === open && "page", onclick: () => go(i) }, p.user ? whoSign : chip(p.sign, p.colour), el("span", { class: "cut" }, p.name)),
      ...inside.map((k) => el("button", { class: "wrow sub", title: k.name, onclick: () => lead(k) }, el("span", { class: "cut" }, k.name))));
  });
  hits.replaceChildren(...(rows.length || !words.length ? rows : [el("p", { class: "none" }, "No Results")]));
  $("side").scrollTop = 0;
  setText($("found"), !words.length ? "" : count ? `${count} found` : "No Results");
}
$("find").addEventListener("input", look);
$("find").addEventListener("keydown", (e) => {
  const all = [...$("hits").querySelectorAll("button")];
  if (e.key === "Escape" && $("find").value) { e.preventDefault(); $("find").value = ""; look(); }
  else if (e.key === "Enter") {
    e.preventDefault();
    const typed = $("find").value.trim().toLowerCase(), page = (fits) => all.find((b) => b.dataset.page && fits(PAGES[b.dataset.page].name.toLowerCase()));
    // The whole name of a page, the whole name of a row, the start of the name of a page, else the first row.
    (page((name) => name === typed) ?? all.find((b) => b.title.toLowerCase() === typed) ?? page((name) => name.startsWith(typed)) ?? all.find((b) => b.matches(".sub")) ?? all[0])?.click();
  } else if (e.key === "ArrowDown") { e.preventDefault(); ($("hits").hidden ? tabs[owner(open)] : all[0])?.focus(); }
});
$("hits").addEventListener("keydown", (e) => {
  const all = [...$("hits").querySelectorAll("button")], i = all.indexOf(document.activeElement), by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (i < 0 || !by) return;
  e.preventDefault();
  (all[i + by] ?? (by < 0 ? $("find") : all[i])).focus();
});

// ---------- the window ----------
const close = () => Promise.resolve(call("close_me")).catch(() => {});
const hello = welcome($("welcome"), $("hello"), { close, still, after: () => tabs[owner(open)].focus({ preventScroll: true }) });
const greets = () => hello.on;
const shut = () => { if (!hello.busy) close(); };
$("close").addEventListener("click", shut);
$("minimize").addEventListener("click", async () => {
  try { const w = await call("front"); if (w?.aumid === "MacIntoPc.Settings") await call("window_action", { hwnd: w.hwnd, action: "minimize" }); } catch { /* it stays */ }
});
/** As high as the screen has room, and back. */
const zoom = () => Promise.resolve(call("settings_zoom")).catch(() => { /* it stays as it is */ });
$("zoom").addEventListener("click", zoom);
// A second press on the head does the same. Before Tauri hears it: its own answer needs a permission that we do not give.
addEventListener("mousedown", (e) => { if (e.button === 0 && e.detail === 2 && e.target.hasAttribute?.("data-tauri-drag-region")) { e.preventDefault(); e.stopImmediatePropagation(); zoom(); } }, true);
addEventListener("keydown", (e) => {
  if (e.defaultPrevented) return;
  const key = e.key.toLowerCase();
  if (e.key === "Escape" && over >= 0) { e.preventDefault(); lift(); }
  else if (e.key === "Escape" || (e.ctrlKey && key === "w") || (greets() && e.altKey && e.key === "F4")) shut();
  else if (greets()) return;
  else if (e.ctrlKey && key === "f" && over < 0) { e.preventDefault(); $("find").focus(); $("find").select(); }
  else if (e.key === "BrowserBack" || (e.altKey && e.key === "ArrowLeft") || (e.ctrlKey && key === "[")) { e.preventDefault(); step(past, ahead); }
  else if (e.key === "BrowserForward" || (e.altKey && e.key === "ArrowRight") || (e.ctrlKey && key === "]")) { e.preventDefault(); step(ahead, past); }
});
document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });
// Windows did not let a part start: its switch is off again by now, and says why. After Start its page opens for that.
on("setting-refused", ({ keys, message }) => {
  const rows = keys.flatMap((k) => places[k] ?? []).filter((s) => s.page >= 0);
  if (rows.length && performance.now() - hello.started < 30000 && !rows.some((s) => s.page === open || s.page === over)) { go(rows[0].page); hello.started = -Infinity; }
  for (const s of rows) say(s.at, message);
  rows.find((s) => s.page === open || s.page === over)?.at.scrollIntoView({ block: "nearest" });
});
// Switched on, but it does not run: { key: why }.
let idle = null;
const showIdle = (map) => { idle = map ?? {}; for (const k in places) for (const s of places[k]) if (s.page >= 0) setText(s.idle, idle[k] ? `Not running: ${idle[k]}` : ""); };
on("parts-idle", showIdle);
call("parts_idle").then((map) => { if (!idle) showIdle(map); }, () => { /* the event brings them */ });

// ---------- start ----------
paint();
turn(FIRST);
const parts = [$("nav"), document.querySelector(".find")];
let kit;
while (!(kit = await dress().catch(() => null))) {
  setText($("title"), "Settings"); $("title").classList.remove("quiet-now");
  for (const n of parts) n.inert = true;
  $("dead").textContent = "Mac_into_pc could not load your settings. Close this window and open it again.";
  await new Promise((again) => addEventListener("focus", again, { once: true }));  // opening the window again tries again
}
for (const n of parts) n.inert = false;
$("dead").textContent = "";
kept.all = kit.settings();
$("pages").append(...sheets.filter((s, i) => !PAGES[i].sheet));

/** The wallpaper of this moment behind the drawings; the old one stays up until the new one is here. */
let picture = null;
const hang = () => {
  const url = wallUrl(live ? Date.now() : 0), img = picture = new Image();
  img.onload = () => { if (img === picture) root.style.setProperty("--sharp", `url("${url}")`); };
  img.src = url;
};
let pack = kept.all.icon_pack;
on("look-changed", (l) => { light(l); hang(); refresh(); });   // the scenes have a day and a night face
on("settings-changed", (v) => { kept.all = v; showRest(); if (v.icon_pack !== pack) { pack = v.icon_pack; marks(); } });
let scale = devicePixelRatio;
addEventListener("resize", () => { if (devicePixelRatio !== scale) { scale = devicePixelRatio; marks(); refresh(); } });   // on another screen the icons have another size
addEventListener("focus", () => { hush(); refresh(); readAccount(); });  // the window is hidden, not closed: old news goes
light(kit.look());
hang();
marks();
showRest();
turn(FIRST);
/** A menu asked for one page: "Dock Settings". The name is the one at the side, one inside a page, or one of an older version. */
const fetchPage = async () => {
  const name = await call("settings_page").catch(() => null);
  if (!name || greets()) return;
  $("find").value = ""; look();
  const [page, title] = OLD[name] ?? [name], i = number(page), k = title && build.known.find((k) => k.page === i && k.name === title && k.node.matches("h2"));
  if (k) lead(k); else if (i >= 0) go(i);
};
on("settings-page", fetchPage);
await Promise.allSettled([readAccount(), fetchPage()]);
painted();

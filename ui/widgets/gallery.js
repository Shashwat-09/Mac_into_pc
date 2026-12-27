// The widget gallery, as on the Mac: a glass sheet that rises from the lower edge while the widgets are edited, and at the right edge the
// widgets of Notification Center. A preview is dragged onto the desktop or into that column, or clicked; its menu names both places.
// Everything it starts (previews, listeners, observers) ends in close().
import { kinds, mount, el, ic, GAP, SIZE, SIZE_NAME } from "./kit.js";
import { list, order, remove, save, changed } from "./store.js";
import { sign } from "./signs.js";
import { openMenu } from "../finder/menu.js";
import { words } from "../desktop/shade.js";
import "./all.js";

const link = el("link", { rel: "stylesheet", href: new URL("gallery.css", import.meta.url).href }); let dressed = false;
const dressing = new Promise((r) => { link.onload = link.onerror = () => { dressed = true; r(); }; }); document.head.append(link);

const EASE = "cubic-bezier(.2, .8, .2, 1)", WIDE = 344, FAR = 4;
/** How large a preview is drawn. */
const DRAWN = { s: .62, m: .62, l: .564 };
const HINT = { desk: "Drag a widget to place it on the desktop\u2026", side: "Drag a widget to the right to place it in Notification Center\u2026" };
const plain = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const why = (e, sentence) => typeof e === "string" && e.trim() && e.length < 91 ? e : sentence;
const inside = (r, x, y) => x >= r.left && x < r.right && y >= r.top && y < r.bottom;
const eat = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
const at = (x, y, k = 1) => `translate(${x}px, ${y}px)${k === 1 ? "" : ` scale(${k})`}`;

/** Where cards of these sizes stand in Notification Center: 344 wide, two small ones side by side. */
export function stack(sizes) {
  let x = 0, y = 0, high = 0;
  const spots = sizes.map((s) => { const [w, h] = SIZE[s]; if (x && x + w > WIDE) { x = 0; y += high + GAP; } const p = { x, y, w, h }; x += w + GAP; high = h; return p; });
  return { spots, high: sizes.length ? y + high : 0 };
}
/** The next one above or below: the nearest row there, and in it the one that is least to the side. Rows end on one line. */
function beside(all, from, way) {
  const r = from.getBoundingClientRect(), mid = (q) => q.left + q.width / 2;
  const there = all.map((n) => [n, n.getBoundingClientRect()]).filter(([n, q]) => n !== from && (way > 0 ? q.top >= r.bottom - 4 : q.bottom <= r.top + 4)); if (!there.length) return null;
  const line = way > 0 ? Math.min(...there.map(([, q]) => q.bottom)) : Math.max(...there.map(([, q]) => q.bottom));
  return there.filter(([, q]) => Math.abs(q.bottom - line) < 40).sort((a, b) => Math.abs(mid(a[1]) - mid(r)) - Math.abs(mid(b[1]) - mid(r)))[0][0];
}

let now = null;
/** host: a full-screen element. place: where a click puts a widget. add(item, { x, y } | null) puts a widget on the desktop, x and y being the upper left corner of the card in client px. It says no
 *  with a sentence, or with null when it has said it itself. `widget-hover` on host tells { x, y, size } while one is dragged there, null when not.
 *  column: whether the column may show from the start: not when it would cover widgets of the desktop. side(on), when given, hears whether it shows.
 *  done(): the person is finished, and the gallery is on its way out. */
export function openGallery(host, { place = "desk", add, side, column = true, say = () => {}, done } = {}) {
  now?.close(true);
  const stop = new AbortController(), { signal } = stop, calm = matchMedia("(prefers-reduced-motion: reduce)").matches, back = document.activeElement;
  const faces = [...kinds.values()].map((f) => ({ ...f, text: plain(`${f.name} ${f.says}`) }));
  const where = place === "side" ? "side" : "desk"; let chosen = "all", query = "", closed = false, mute = false, drag = null, hovering = false;

  // ---------- the sheet ----------
  const find = el("input", { class: "field", type: "text", placeholder: "Search Widgets", "aria-label": "Search Widgets", spellcheck: "false", autocomplete: "off", maxlength: "60" });
  const row = (kind, name) => el("button", { class: "gal-row", type: "button", role: "option", tabindex: "-1", "data-kind": kind, onclick: () => choose(kind) }, el("span", { class: "gal-chip", "data-kind": kind }, sign(kind, 19)), el("span", { class: "cut" }, name));
  const rows = new Map([["all", row("all", "All Widgets")], ...faces.map((f) => [f.kind, row(f.kind, f.name)])]);
  const lines = el("div", { class: "gal-list scroll", role: "listbox", "aria-label": "Kinds of Widgets" }, ...rows.values());
  const cells = faces.flatMap((f) => f.sizes.map((size) => cell(f, size)));
  const none = el("p", { class: "gal-none", role: "status" }), body = el("div", { class: "gal-body scroll" }, ...cells, none);
  const hint = el("p", { class: "gal-hint", role: "status" }), bye = el("button", { class: "btn main", type: "button", onclick: finish }, "Done");
  const sheet = el("section", { class: "gal-sheet gal-glass", role: "dialog", "aria-label": "Widget Gallery", tabindex: "-1" },
    el("div", { class: "gal-left" }, el("label", { class: "gal-find" }, ic("search"), find), lines), body, el("div", { class: "gal-foot" }, hint, bye));
  // ---------- the column ----------
  const board = el("div", { class: "gal-stack", role: "list" }), empty = el("p", { class: "gal-empty" }, sign("slots", 32), "Drag widgets here to add them to Notification Center"), tip = el("p", { class: "sr", id: "gal-tip" }, "Alt with an arrow key moves it, Delete removes it.");
  const roll = el("div", { class: "gal-scroll scroll" }, board, empty), col = el("section", { class: "gal-col", role: "group", "aria-label": "Widgets in Notification Center", tabindex: "-1", hidden: true }, roll, el("button", { class: "gal-bye", type: "button", onclick: finish }, "Done"), tip);
  const root = el("div", { class: "gal", style: "pointer-events:none" }, sheet, col);   // here: a rule of the page for what lies in the host is stronger than a class
  let mine = [], carry = null, busy = 0, rolling = 0;   // mine: [{ id, size, name, box, card, w }], carry: the one that is dragged, as an outline

  const tell = (s) => { if (hint.textContent !== s) hint.textContent = s; };
  const shown = () => cells.filter((c) => !c.hidden);

  // ---------- previews ----------
  function cell(f, size) {
    const seat = el("div", { class: "gal-slot", style: `--w:${SIZE[size][0]};--h:${SIZE[size][1]};--k:${DRAWN[size]}` });
    const n = el("div", { class: "gal-cell", role: "button", tabindex: "-1", "aria-label": `Add ${f.name}, ${SIZE_NAME[size]}`, "data-kind": f.kind, "data-size": size }, el("div", { class: "gal-stage" }, seat), el("b", {}, f.name), el("p", {}, f.says));
    seat.append(el("span", { class: "gal-plus", "aria-hidden": "true" }, ic("plus")));
    Object.assign(n, { face: f, size, seat, w: null });
    n.addEventListener("click", () => { if (!mute) take(n); });
    n.addEventListener("contextmenu", (e) => { const r = seat.getBoundingClientRect(); openMenu([["Add to Desktop", "desk"], ["Add to Notification Center", "side"]].map(([label, to]) => ({ label, run: () => take(n, to) })), e.button === 2 ? { x: e.clientX, y: e.clientY } : { x: r.left + 20, y: r.top + 20 }, `${f.name}, ${SIZE_NAME[size]}`); });
    n.addEventListener("pointerdown", (e) => { if (!seat.classList.contains("out")) pull(e, n, lift(n)); });
    n.addEventListener("focus", () => { for (const c of cells) c.tabIndex = c === n ? 0 : -1; });
    return n;
  }
  // Made when it comes into view, and once: choosing and searching only show and hide.
  const build = (n) => { if (n.w || closed) return; n.w = mount({ id: "", kind: n.face.kind, size: n.size, place: where, x: 0, y: 0, opt: {} }, { preview: true }); n.seat.prepend(n.w.node); };
  const watch = new IntersectionObserver((seen) => { for (const s of seen) if (s.isIntersecting) { watch.unobserve(s.target); build(s.target); } }, { root: body, rootMargin: "60px" });

  function show() {
    const words = plain(query).split(/\s+/).filter(Boolean), hits = faces.filter((f) => words.every((w) => f.text.includes(w))), has = (k) => hits.some((f) => f.kind === k);
    if (!has(chosen)) chosen = "all";
    const some = chosen === "all" ? hits : hits.filter((f) => f.kind === chosen);
    for (const [k, r] of rows) { r.hidden = k !== "all" && !has(k); r.setAttribute("aria-selected", k === chosen); r.tabIndex = k === chosen ? 0 : -1; }
    for (const c of cells) c.hidden = !some.includes(c.face); body.scrollTop = 0;
    none.replaceChildren(...(hits.length ? [] : ["No widget found for \u201c", el("bdi", {}, query.trim()), "\u201d."])); none.hidden = !!hits.length;
    const seen = shown(); for (const c of cells) c.tabIndex = -1; if (seen[0]) seen[0].tabIndex = 0;
  }
  function choose(kind) { if (chosen !== kind) { chosen = kind; tell(HINT[where]); show(); } rows.get(kind).scrollIntoView({ block: "nearest" }); }
  /** The blurred wallpaper lies still while the glass moves over it: `fixed` would jump, because a moved sheet has its own ground. */
  const glass = () => { sheet.style.setProperty("--gx", -sheet.offsetLeft + "px"); sheet.style.setProperty("--gy", -sheet.offsetTop + "px"); ink(); };
  /** The words over the empty column stand straight on the wallpaper. */
  const ink = () => { if (empty.hidden || col.hidden) return; const r = empty.getBoundingClientRect(); empty.style.setProperty("--halo", words([[r.x, r.y, r.width, r.height]]).halo[0]); };
  const sized = new ResizeObserver(glass);

  // ---------- adding ----------
  async function put(n, point) {
    try { const got = await add?.({ kind: n.face.kind, size: n.size, place: "desk", opt: {} }, point); if (got !== null) tell(`${n.face.name} is on the desktop.`); return got !== null; }
    catch (e) { say(why(e, "This widget could not be added.")); return false; }
  }
  /** Into the column, before the one that is `i`th now; without a number at the end. */
  async function putSide(n, i = null) {
    busy++; let id = null;
    try {
      ({ id } = await save({ kind: n.face.kind, size: n.size, place: "side", opt: {} }));
      const ids = list("side").map((x) => x.id).filter((x) => x !== id); if (i != null && i < ids.length) await order([...ids.slice(0, i), id, ...ids.slice(i)]);
      tell(`${n.face.name} is in Notification Center.`);
    } catch (e) { say(why(e, id ? "The order could not be kept." : "This widget could not be added.")); }
    busy--; return id;
  }
  async function take(n, to = where) {
    if (!calm) n.querySelector(".gal-plus").animate([{ transform: "none" }, { transform: "scale(1.3)" }, { transform: "none" }], { duration: 200 });
    if (to === "desk") return void put(n, null);
    unfold(true); const id = await putSide(n); if (closed) return; sync(); mine.find((m) => m.id === id)?.box.scrollIntoView({ block: "nearest" });
  }

  // ---------- dragging ----------
  /** Follows the pointer from a press on n. begin(event, x, y) after 4 px, then move(event), at last end(event), or away() when it is called off. */
  function pull(e, n, { begin, move, end, away }) {
    mute = false; if (e.button || drag || closed) return;
    const id = e.pointerId, x0 = e.clientX, y0 = e.clientY, s = new AbortController(), o = { signal: s.signal }; let on = false;
    const off = () => { s.abort(); drag = null; root.classList.remove("drag", "off"); try { n.releasePointerCapture(id); } catch { /* it is gone already */ } };
    const cancel = () => { off(); if (on) away(); };
    drag = { cancel, get on() { return on; } };
    try { n.setPointerCapture(id); } catch { /* not a pointer of this page */ }
    n.addEventListener("pointermove", (m) => {
      if (m.pointerId !== id) return;
      if (!on) { if (Math.hypot(m.clientX - x0, m.clientY - y0) < FAR) return; on = mute = true; root.classList.add("drag"); begin(m, x0, y0); }
      move(m);
    }, o);
    n.addEventListener("pointerup", (u) => { if (u.pointerId !== id) return; off(); if (on) end(u); }, o);
    n.addEventListener("pointercancel", cancel, o); n.addEventListener("lostpointercapture", cancel, o); addEventListener("blur", (b) => { if (b.target === window) cancel(); }, o);
  }
  /** The card in its real size under the pointer. `node` is lent from its place and goes back there. */
  function flight(node, home, x0, y0) {
    const r = home.getBoundingClientRect(), [w, h] = [node.offsetWidth, node.offsetHeight], from = r.width / w, dx = Math.min(w, Math.max(0, (x0 - r.left) / from)), dy = Math.min(h, Math.max(0, (y0 - r.top) / from));
    const layer = el("div", { class: "gal-fly", "aria-hidden": "true" }), f = { x: 0, y: 0, w, h, layer };
    home.classList.add("out"); layer.append(node); root.append(layer);
    if (!calm && from !== 1) { node.style.transformOrigin = `${dx}px ${dy}px`; node.animate([{ transform: `scale(${from})` }, { transform: "none" }], { duration: 160, easing: EASE }).onfinish = () => { node.style.transformOrigin = ""; }; }
    f.spot = () => ({ x: f.x, y: f.y });
    f.to = (e) => { f.x = Math.round(e.clientX - dx); f.y = Math.round(e.clientY - dy); layer.style.transform = at(f.x, f.y); };
    f.home = () => { node.style.transformOrigin = ""; home.prepend(node); home.classList.remove("out"); layer.remove(); };
    /** Glides to its place, then lies in it. */
    f.land = (then = f.home, to = home) => {
      const q = to.getBoundingClientRect(); if (calm || closed) return then();
      const a = layer.animate([{ transform: at(f.x, f.y) }, { transform: at(q.left, q.top, q.width / w) }], { duration: 200, easing: EASE, fill: "forwards" }); a.onfinish = a.oncancel = () => then();
    };
    return f;
  }
  const hover = (detail) => { if (detail || hovering) host.dispatchEvent(new CustomEvent("widget-hover", { detail })); hovering = !!detail; };
  /** A preview: over the sheet it means nothing; off it, the desktop or the column is asked to take it. */
  function lift(n) {
    let f, area, target;
    return {
      begin(e, x, y) { build(n); tell(HINT[where]); f = flight(n.w.node, n.seat, x, y); area = sheet.getBoundingClientRect(); target = col.hidden ? null : col.getBoundingClientRect(); },
      move(e) {
        f.to(e); const over = inside(area, e.clientX, e.clientY), aside = target && !over && inside(target, e.clientX, e.clientY); root.classList.toggle("off", !over);
        hover(over || aside ? null : { ...f.spot(), size: n.size });
        if (aside) { carry ??= hold(n); aim(f, e); } else letGo();
      },
      async end(e) {
        hover(null);
        if (carry) { const c = carry, i = mine.indexOf(c), kept = putSide(n, i); carry = null; return f.land(async () => { const id = await kept; f.home(); drop(c); if (!closed) sync(); if (id) mine.find((m) => m.id === id)?.box.scrollIntoView({ block: "nearest" }); }, spot(c)); }
        if (inside(area, e.clientX, e.clientY)) return f.land(() => { f.home(); sync(); });
        return await put(n, f.spot()) ? f.home() : f.land();
      },
      away() { hover(null); letGo(); f.land(() => { f.home(); sync(); }); },
    };
  }

  // ---------- the column: order, minus, arrows ----------
  /** The outline that keeps a place for a preview. */
  const hold = (n) => { const box = el("div", { class: "gal-item out" }); board.append(box); const c = { id: "", size: n.size, box }; mine.push(c); return c; };
  const drop = (c) => { c.box.remove(); mine = mine.filter((m) => m !== c); };
  const letGo = () => { if (carry && !carry.id) { drop(carry); carry = null; lay(); } };
  function lay() {
    const { spots, high } = stack(mine.map((m) => m.size)); board.style.height = high + "px"; empty.hidden = !!mine.length; ink();
    mine.forEach((m, i) => { const s = spots[i]; m.box.style.cssText = `width:${s.w}px;height:${s.h}px;transform:${at(s.x, s.y)}`; });
  }
  /** The outline goes where the card would lie nearest to where it is held. */
  function aim(f, e) {
    const rest = mine.filter((m) => m !== carry), b = board.getBoundingClientRect(), x = f.x - b.left, y = f.y - b.top; let best = 0, least = Infinity;
    for (let i = 0; i <= rest.length; i++) { const s = stack([...rest.slice(0, i), carry, ...rest.slice(i)].map((m) => m.size)).spots[i], d = Math.hypot(s.x - x, s.y - y); if (d < least - .5) { least = d; best = i; } }
    const next = [...rest.slice(0, best), carry, ...rest.slice(best)]; if (next.some((m, i) => m !== mine[i]) || !carry.box.style.width) { mine = next; lay(); }
    // Near an edge a long column goes on by itself.
    cancelAnimationFrame(rolling); const r = roll.getBoundingClientRect(), v = e.clientY < r.top + 40 ? -7 : e.clientY > r.bottom - 40 ? 7 : 0;
    if (v) rolling = requestAnimationFrame(() => { const was = roll.scrollTop; if (carry) roll.scrollTop += v; if (roll.scrollTop !== was) aim(f, e); });
  }
  const label = () => mine.forEach((m, i) => m.box.setAttribute("aria-label", `${m.name}, ${SIZE_NAME[m.size]}, ${i + 1} of ${mine.length}`));
  function lead(m) { for (const x of mine) { const on = x === m; x.box.tabIndex = on ? 0 : -1; x.box.lastChild.tabIndex = on ? 0 : -1; } }
  function item(i) {
    const w = mount(i, { side: true, say }), name = kinds.get(i.kind)?.name ?? "Widget", card = el("div", { class: "gal-card", inert: true }, w.node);
    const box = el("div", { class: "gal-item", role: "listitem", tabindex: "-1", "aria-describedby": "gal-tip" }, card, el("button", { class: "gal-minus", type: "button", tabindex: "-1", "aria-label": `Remove ${name}`, title: "Remove", onclick: () => { if (!mute) away(m); } }, ic("minus")));
    const m = { id: i.id, size: i.size, name, box, card, w };
    box.addEventListener("focusin", () => lead(m)); box.addEventListener("pointerdown", (e) => { mute = false; if (!e.target.closest(".gal-minus") && !box.classList.contains("out")) { box.focus({ preventScroll: true }); pull(e, box, carried(m)); } });
    return m;
  }
  /** What the list says now. Later when something is on its way or held in the hand. */
  function sync() {
    if (col.hidden || busy || closed || drag?.on) return;
    const had = new Map(mine.map((m) => [m.id, m])), focus = document.activeElement;
    mine = list("side").map((i) => { const m = had.get(i.id); if (!m) return item(i); had.delete(i.id); m.w.set(i); m.size = i.size; return m; });
    for (const m of had.values()) { m.w?.stop(); m.box.remove(); }
    // moveBefore keeps focus and movement; without it the focus is given back.
    mine.forEach((m, i) => { const there = board.children[i] ?? null; if (there !== m.box) m.box.isConnected && board.moveBefore ? board.moveBefore(m.box, there) : board.insertBefore(m.box, there); });
    if (focus !== document.activeElement && board.contains(focus)) focus.focus({ preventScroll: true });
    lay(); label(); if (!mine.some((m) => m.box.tabIndex === 0)) lead(mine[0]);
  }
  /** The order as `mine` has it. Several in a row are kept one after the other, the last answer counts. */
  let turn = Promise.resolve();
  function keep(m) {
    const ids = mine.map((x) => x.id); busy++; label(); tell(`${m.name} is number ${mine.indexOf(m) + 1} of ${mine.length} now.`);
    turn = turn.then(() => order(ids)).catch((e) => say(why(e, "The order could not be kept."))).then(() => { busy--; sync(); });
  }
  function carried(m) {
    let f, was, area;
    const lie = () => { m.box.prepend(m.card); m.box.classList.remove("out"); f.layer.remove(); sync(); };
    return {
      begin(e, x, y) { was = [...mine]; carry = m; area = col.getBoundingClientRect(); f = flight(m.card, m.box, x, y); },
      move(e) { f.to(e); if (inside(area, e.clientX, e.clientY)) aim(f, e); else if (was.some((x, i) => x !== mine[i])) { mine = [...was]; lay(); } },
      end() { carry = null; if (was.some((x, i) => x !== mine[i])) keep(m); f.land(lie, spot(m)); },
      away() { carry = null; mine = [...was]; lay(); f.land(lie, spot(m)); },
    };
  }
  /** Where a card will lie, although it may still be on its way there. */
  const spot = (m) => ({ getBoundingClientRect: () => { const b = board.getBoundingClientRect(), s = stack(mine.map((x) => x.size)).spots[mine.indexOf(m)] ?? { x: 0, y: 0, w: 164 }; return { left: b.left + s.x, top: b.top + s.y, width: s.w }; } });
  async function away(m) {
    const i = mine.indexOf(m), held = m.box.contains(document.activeElement); busy++;
    try { await remove(m.id); tell(`${m.name} was removed.`); } catch (e) { say(why(e, "This widget could not be removed.")); }
    busy--; if (closed) return; sync(); if (held) (mine[Math.min(i, mine.length - 1)]?.box ?? find).focus({ preventScroll: true });
  }
  function step(m, by) { const i = mine.indexOf(m), j = i + by; if (j < 0 || j >= mine.length) return; mine.splice(i, 1); mine.splice(j, 0, m); lay(); keep(m); m.box.scrollIntoView({ block: "nearest" }); }
  const unhear = changed(() => sync());

  // ---------- the column comes ----------
  function unfold(slide) {
    if (!col.hidden || closed) return; col.hidden = false; side?.(true); sync();
    if (slide && !calm) col.animate([{ transform: "translateX(110%)" }, { transform: "none" }], { duration: 240, easing: EASE });
  }

  // ---------- keys ----------
  const near = (n) => { n?.focus({ preventScroll: true }); n?.scrollIntoView({ block: "nearest" }); return !!n; };
  const seenRows = () => [...rows.values()].filter((r) => !r.hidden), lit = () => rows.get(chosen), lead1 = () => shown().find((c) => c.tabIndex === 0);
  /** A widget of the desktop, or the minus on it: the only things outside that belong to the editing. */
  const ofWidget = (n) => { for (let p = n, i = 0; p && i < 3; p = p.parentElement, i++) { const c = p.matches(".w") ? 1 : p.querySelectorAll(".w").length; if (c) return c === 1; } return false; };
  const stops = (r) => [...r.querySelectorAll("button, input, [tabindex]")].filter((n) => n.tabIndex >= 0 && !n.disabled && !n.closest("[inert]") && n.checkVisibility());
  function tab(e) {
    const t = e.target, own = root.contains(t); if (!own && t.closest?.("[role=dialog], .pop-menu")) return;
    const all = [...stops(root), ...stops(document).filter((n) => !root.contains(n) && ofWidget(n))], i = all.indexOf(t);
    eat(e); near(i < 0 ? all.at(e.shiftKey ? -1 : 0) : all[(i + (e.shiftKey ? -1 : 1) + all.length) % all.length]);
  }
  function keys(e) {
    const t = e.target, key = e.key;
    if (drag) { eat(e); if (key === "Escape") drag.cancel(); return; }
    if (e.isComposing) return; if (key === "Tab") return tab(e);
    if (!root.contains(t) && t !== document.body && t !== host) return;
    if (key === "Escape") { eat(e); if (!query) return finish(); find.value = query = ""; show(); near(find); return; }
    const way = { ArrowUp: -1, ArrowDown: 1, ArrowLeft: -1, ArrowRight: 1 }[key], flat = key === "ArrowLeft" || key === "ArrowRight", press = key === "Enter" || key === " "; let hit = true;
    const c = t.closest?.(".gal-cell"), m = mine.find((x) => x.box === t || x.box.contains(t));
    if (e.ctrlKey || e.metaKey) return;
    if (t === find) { if (key === "ArrowDown") near(lit()); else if (key === "Enter") near(lead1()); else hit = false; }
    else if (lines.contains(t) && !press) {
      const all = seenRows(), i = all.indexOf(t), to = key === "Home" ? 0 : key === "End" ? all.length - 1 : way && !flat ? i + way : null;
      if (key === "ArrowRight") near(lead1()); else if (to === -1) near(find); else if (to != null) { if (all[to]) { choose(all[to].dataset.kind); near(all[to]); } } else hit = false;
    } else if (lines.contains(t)) { choose(t.dataset.kind); near(lead1()); }
    else if (c) {
      const all = shown(), i = all.indexOf(c);
      if (press) { if (!e.repeat) take(c); } else if (key === "Home") near(all[0]); else if (key === "End") near(all.at(-1));
      else if (flat) all[i + way] ? near(all[i + way]) : near(way < 0 ? lit() : mine.find((x) => x.box.tabIndex === 0)?.box); else if (way) near(beside(all, c, way)); else hit = false;
    } else if (m) {
      const i = mine.indexOf(m), all = mine.map((x) => x.box);
      if (way && e.altKey) step(m, way); else if (key === "Delete" || key === "Backspace") away(m);
      else if (key === "ArrowLeft" && !stack(mine.map((x) => x.size)).spots[i].x) near(lead1()); else if (flat) near(all[i + way]); else if (way) near(beside(all, m.box, way) ?? all[i + way]); else hit = false;
    } else hit = false;
    if (hit) return eat(e);
    // Letters go into the search field from everywhere in the sheet.
    if (key.length === 1 && key !== " " && !e.altKey && t !== find && root.contains(t)) near(find);
  }

  // ---------- begin and end ----------
  function finish() { if (closed) return; close(); done?.(); }
  function close(quick = false) {
    if (closed) return; drag?.cancel(); closed = true; hover(null); stop.abort(); watch.disconnect(); sized.disconnect(); unhear(); cancelAnimationFrame(rolling);
    for (const c of cells) c.w?.stop(); for (const m of mine) m.w?.stop();
    if (now === me) now = null; const held = root.contains(document.activeElement); root.inert = true; if (held) back?.isConnected && back !== document.body ? back.focus({ preventScroll: true }) : document.activeElement?.blur();
    if (quick || !dressed) return root.remove();
    const o = { duration: 180, easing: "ease-in", fill: "forwards" }, fade = [{ opacity: 1 }, { opacity: 0 }];
    sheet.animate(calm ? fade : [{ transform: "none" }, { transform: `translateY(${innerHeight - sheet.offsetTop}px)` }], o); if (!col.hidden) col.animate(calm ? fade : [{ transform: "none" }, { transform: "translateX(110%)" }], o);
    setTimeout(() => root.remove(), 180);
  }
  const me = now = { close: (quick) => close(quick === true) };

  // What happens in here is not for the desktop below: no lasso, no Delete for its files.
  for (const type of ["pointerdown", "mousedown", "click", "dblclick", "keydown", "keyup", "contextmenu", "copy", "cut", "paste", "dragstart"]) root.addEventListener(type, (e) => { e.stopPropagation(); if (type === "contextmenu" || type === "dragstart") e.preventDefault(); });
  addEventListener("keydown", keys, { signal, capture: true });
  find.addEventListener("input", () => { query = find.value; chosen = "all"; tell(HINT[where]); show(); });
  function start() {
    if (closed) return; root.style.visibility = ""; tell(HINT[where]); show(); if (column || where === "side") { col.hidden = false; side?.(true); rolling = requestAnimationFrame(sync); } glass();   // the sheet first, the cards of the column with the next picture
    for (const c of cells) watch.observe(c); sized.observe(body); sized.observe(root); find.focus({ preventScroll: true });
    const o = { duration: 240, easing: EASE }, fade = [{ opacity: 0 }, { opacity: 1 }];
    sheet.animate(calm ? fade : [{ transform: `translateY(${innerHeight - sheet.offsetTop}px)` }, { transform: "none" }], o); if (!col.hidden) col.animate(calm ? fade : [{ transform: "translateX(110%)" }, { transform: "none" }], o);
  }
  root.style.visibility = "hidden"; host.append(root); dressed ? start() : dressing.then(start);
  return me;
}

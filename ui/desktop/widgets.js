// The widgets on the desktop: cards over the icons, moved, sized and removed here. Where they may stand: board.js; what is in them:
// ui/widgets. That part is only loaded when there is something to show, and the icons never wait long for it.
import { live, call, on, wallUrl } from "../bridge.js";
import { el, openMenu, menuOpen } from "../finder/menu.js";
import { ahead, board, free, land, rectOf, settle } from "./board.js";
import { veil } from "./shade.js";

const CONTROL = "button, input, textarea, select, [contenteditable], a", FIELD = "input, textarea, select, [contenteditable]", EASE = "cubic-bezier(.2, .8, .2, 1)";
const calm = matchMedia("(prefers-reduced-motion: reduce)"), wait = (ms) => new Promise((r) => setTimeout(r, ms));
const same = (a, b) => a && b && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

/** layer, wall: elements of the page. icons: what nobody may touch while editing. screen() -> { w, h, top, bottom }. settings() as they are.
 *  say(sentence), fail(error). changed(): the icons have to be placed anew. begun(), ended(): editing. paper(turn): address of the wallpaper. */
export function createWidgets({ layer, wall, icons, screen, settings, say, fail, changed, begun, ended, paper = wallUrl }) {
  const root = document.documentElement, cards = new Map(), wish = new Map(), busy = new Map(), held = new Set(), gone = new Set(), spot = el("div", "d-spot"); spot.hidden = true;
  let kit = null, store = null, others = [], active = false, drawn = false, at = new Map(), rects = [];
  let front = live ? document.hasFocus() : !new URLSearchParams(location.search).has("away"), mono = false;

  // ---------- what there is ----------
  /** As the app keeps them, with what is on its way to it. */
  const items = () => active && store ? store.list("desk").filter((i) => !gone.has(i.id)).map((i) => wish.has(i.id) ? { ...i, ...wish.get(i.id) } : i) : [];
  const item = (id) => items().find((i) => i.id === id), here = () => board(screen()), face = (i) => kit?.kinds.get(i.kind), nameOf = (i) => face(i)?.name ?? "Widget";
  let starting = null, facing = null, ready = Promise.resolve();
  /** Ends when the list is there: the icons know then where not to stand. */
  const start = () => starting ??= (async () => {
    [kit, store] = await Promise.all([import("../widgets/kit.js"), import("../widgets/store.js")]);
    on("widgets-changed", (s) => { if (s?.others) others = s.others; });   // before the store hears it: it calls sync
    for (let s = 1; ; s = Math.min(30, s * 2)) { try { others = (await store.load())?.others ?? []; break; } catch (e) { console.warn("widgets", e); await wait(s * 1000); } }
    store.changed(() => sync()); if (items().length) ready = faces();
  })().catch((e) => { console.error("widgets", e); starting = null; kit = store = null; });
  /** The kinds and their first data. The weather may be slow: its card fills then. */
  const faces = () => facing ??= (async () => { try { await import("../widgets/all.js"); } catch (e) { console.error("widgets", e); } await Promise.race([kit.begin(), wait(700)]); drawn = true; sync(false); })();
  /** The settings have changed, or are there for the first time. */
  async function look() {
    const yes = !!settings().widgets; tone(); if (yes === active) return; active = yes;
    if (yes) { await start(); sync(); } else { if (editing) finish(); sync(); }
  }

  /** While the column of Notification Center shows at the right edge, nothing of the desktop lands there. */
  const STRIP = 358; let strip = false;
  const taken = () => strip ? [...others, [innerWidth - STRIP, 0, STRIP, innerHeight]] : others, below = (r) => r.x + r.w > innerWidth - STRIP;
  function cover(on) { strip = on; for (const c of cards.values()) c.box.classList.toggle("under", on && !!c.r && below(c.r)); }

  // ---------- drawing ----------
  /** In colour while the desktop is in front, as the setting says. A card that builds itself anew loses the class. */
  function tone() { const s = settings().widget_style; mono = !editing && (s === "mono" || (s !== "color" && !front)); for (const c of cards.values()) c.w.node.classList.toggle("mono", mono); }
  const watch = new MutationObserver((l) => { for (const { target: n } of l) if (n.classList.contains("mono") !== mono) n.classList.toggle("mono", mono); });
  function make(i) {
    const box = el("div", "d-box"), w = kit.mount(i, { save: (id, patch) => keep(id, { opt: { ...(item(id) ?? store.get(id))?.opt, ...patch } }, true), say, options: choose }), minus = el("button", "d-minus"), c = { id: i.id, box, w, minus, r: null, from: null };
    box.tabIndex = 0; box.card = c; box.setAttribute("role", "group"); minus.type = "button"; minus.addEventListener("click", () => remove(c.id));
    w.node.classList.toggle("mono", mono); w.node.inert = editing; watch.observe(w.node, { attributes: true, attributeFilter: ["class"] });
    box.append(w.node, minus); layer.append(box); cards.set(i.id, c); return c;
  }
  function drop(c, soft) {
    if (drag?.c === c) endDrag(); if (press?.c === c) press = null; cards.delete(c.id); c.w.stop(); const had = c.box.contains(document.activeElement); c.box.inert = true;
    if (had) (editing ? [...cards.values()][0]?.box ?? layer : icons[0]).focus({ preventScroll: true });
    if (!soft || calm.matches) return c.box.remove();
    c.box.animate({ opacity: [1, 0], scale: [1, .9] }, { duration: 160, easing: "ease-out", fill: "forwards" }).finished.finally(() => c.box.remove());
  }
  function put(c, r, glide) {
    if (drag?.c === c) return; const from = c.from ?? (glide && c.r && !same(c.r, r) ? c.box.getBoundingClientRect() : null); c.from = null; if (same(c.r, r) && !from) return;
    c.r = r; const s = c.box.style; s.left = r.x + "px"; s.top = r.y + "px"; s.width = r.w + "px"; s.height = r.h + "px"; ground(c, r.x, r.y);
    c.move?.cancel(); if (from && !calm.matches) c.move = c.box.animate({ transform: [`translate(${from.left - r.x}px,${from.top - r.y}px)`, "none"] }, { duration: 220, easing: EASE });
  }
  /** Where the blurred wallpaper of a calm card begins, and how much shade its white words need over that piece. */
  const ground = (c, x, y) => { c.box.style.setProperty("--x", -x + "px"); c.box.style.setProperty("--y", -y + "px"); if (c.r) c.box.style.setProperty("--veil", veil([x, y, c.r.w, c.r.h]).toFixed(3)); };
  const shade = () => { for (const c of cards.values()) if (c.r) ground(c, c.r.x, c.r.y); };
  /** Everything to its place on this screen. */
  function lay(glide = false) {
    const all = items(), b = here(); if (all.length && !facing) ready = faces(); at = settle(all, b, others);
    const shown = all.filter((i) => at.has(i.id)); rects = shown.map((i) => rectOf(b, { size: i.size, ...at.get(i.id) }));
    for (const c of [...cards.values()]) if (!at.has(c.id)) drop(c, glide);
    if (drawn) shown.forEach((i, n) => {
      let c = cards.get(i.id); const fresh = !c; if (fresh) c = make(i); else c.w.set(i);
      const said = `${nameOf(i)}, ${kit.SIZE_NAME[i.size] ?? "Small"}`; if (c.said !== said) { c.said = said; c.box.setAttribute("aria-label", said); c.minus.setAttribute("aria-label", `Remove ${nameOf(i)}`); }
      put(c, rects[n], glide && !fresh); if (fresh && glide && !calm.matches) c.box.animate({ opacity: [0, 1], scale: [.9, 1] }, { duration: 200, easing: EASE });
    });
    if (!spot.isConnected && cards.size) layer.prepend(spot); layer.hidden = !cards.size && !editing;
  }
  /** After any change of the list. The icons only move when the ground under them did. */
  function sync(glide = true) { const was = JSON.stringify(rects); lay(glide); if (JSON.stringify(rects) !== was) changed(); }
  const outline = (r) => { spot.hidden = !r; if (r) { if (!spot.isConnected) layer.prepend(spot); spot.style.width = r.w + "px"; spot.style.height = r.h + "px"; spot.style.transform = `translate(${r.x}px,${r.y}px)`; } };

  // ---------- changing ----------
  /** Shown at once, then told to the app, one wish after the other. When it says no all goes back, except what was written in a card (`hold`).
   *  Never fails: the sentence was shown then. True when it is kept. */
  function keep(id, patch, hold = false) {
    wish.set(id, { ...wish.get(id), ...patch }); if (hold) held.add(id); if (leaving) return flush(id); sync(); if (!busy.has(id)) busy.set(id, send(id)); return busy.get(id);
  }
  /** The page goes: what waits for its turn is told now, all at once. */
  let leaving = false; const flush = (id) => store.get(id) ? store.save({ ...store.get(id), ...wish.get(id) }).then(() => true, () => false) : false;
  addEventListener("pagehide", () => { leaving = true; for (const id of wish.keys()) flush(id); }); addEventListener("pageshow", () => { leaving = false; });
  async function send(id) {
    let ok = true;
    try {
      for (let p; (p = wish.get(id)) && store.get(id);) { await store.save({ ...store.get(id), ...p }); if (wish.get(id) === p) wish.delete(id); }
      if (!store.get(id)) wish.delete(id); held.delete(id);
    } catch (e) { ok = false; const { opt } = wish.get(id) ?? {}; held.has(id) && opt ? wish.set(id, { opt }) : wish.delete(id); if (!held.has(id)) fail(e); }   // a note says so itself
    busy.delete(id); sync(); return ok;
  }
  async function remove(id) { if (gone.has(id)) return; gone.add(id); sync(); try { await store.remove(id); } catch (e) { fail(e); } gone.delete(id); sync(); }
  function resize(id, size) {
    const i = item(id), r = cards.get(id)?.r; if (!i || !r || i.size === size) return;
    const p = land(items(), here(), { id, size }, r.x, r.y, taken()); p ? keep(id, { size, ...p }) : say("There is no room for this size.");
  }
  function step(id, dx, dy) { const i = item(id), p = i && ahead(items(), here(), { ...i, ...at.get(id) }, dx, dy, taken()); if (p) keep(id, p); }
  /** The place for a new card whose upper left corner is held at a point. */
  const under = (size, { x, y }) => land(items(), here(), { id: "", size }, x, y, taken());
  let adding = Promise.resolve();
  /** A new one from the gallery, at a point of the screen or at the first free place. Gives the item, or says no with a sentence that the
   *  gallery shows. One after the other: two clicks do not find the same place. */
  const add = (it, point = null) => adding = adding.catch(() => {}).then(async () => {
    outline(null); const p = point ? under(it.size, point) : free(items(), here(), it.size, taken());
    if (!p) throw "There is no room for another widget. Remove one first.";
    return store.save({ ...it, id: "", place: "desk", ...p });
  });

  // ---------- mouse ----------
  let press = null, drag = null, had = null, hauled = false, moved = false, bare = false;
  const cardOf = (t) => t?.closest?.(".d-box")?.card ?? null, area = (n) => { const r = n.getBoundingClientRect(); return r.width * r.height; };
  /** What a press belongs to in a card, not to the card. One that is nearly all button (Calendar, Weather) moves all the same: a click is still one. */
  const control = (t, c) => { const n = t.closest(CONTROL); return !!n && !(n.matches("button, a") && area(n) >= .6 * area(c.box)); };
  // Before a menu or the options hear it: a click that only closes them does not end the editing.
  addEventListener("pointerdown", (e) => { had = document.activeElement; moved = hauled = false; bare = editing && e.target === layer && !e.button && !menuOpen() && !choosing; }, true);
  layer.addEventListener("pointerdown", (e) => {
    const c = cardOf(e.target); if (!c || e.button || drag || e.target.closest(".d-minus") || (!editing && control(e.target, c))) return;
    press = { c, x: e.clientX, y: e.clientY, id: e.pointerId };
  });
  addEventListener("pointermove", (e) => {
    if (drag) return haul(e); if (!press || Math.hypot(e.clientX - press.x, e.clientY - press.y) <= 4) return;
    const q = press; press = null; if (!(e.buttons & 1) || !cards.has(q.c.id)) return;
    q.c.move?.finish(); hauled = true; drag = { ...q, to: null }; q.c.box.classList.add("lifted"); try { q.c.box.setPointerCapture(q.id); } catch { /* the pointer is gone */ } haul(e);
  });
  function haul(e) {
    const { c } = drag, dx = e.clientX - drag.x, dy = e.clientY - drag.y, i = item(c.id), b = here(); if (!i) return;
    c.box.style.translate = `${dx}px ${dy}px`; if (mono) ground(c, c.r.x + dx, c.r.y + dy);
    drag.to = land(items(), b, i, c.r.x + dx, c.r.y + dy, taken()); outline(drag.to && rectOf(b, { size: i.size, ...drag.to }));
  }
  /** Let go: it glides from where it is held to where it belongs. */
  function endDrag() { const d = drag; if (!d) return null; drag = null; outline(null); d.c.from = d.c.box.getBoundingClientRect(); d.c.box.classList.remove("lifted"); d.c.box.style.translate = ""; ground(d.c, d.c.r.x, d.c.r.y); return d; }
  const putBack = () => { press = null; if (endDrag()) lay(true); };
  addEventListener("pointerup", () => {
    press = null; if (hauled) { hauled = false; moved = true; setTimeout(() => { moved = false; }); }   // the click that follows is none, also after Esc
    const d = endDrag(); if (!d) return;
    const p = at.get(d.c.id); d.to && p && (d.to.x !== p.x || d.to.y !== p.y) ? keep(d.c.id, d.to) : lay(true);
  });
  addEventListener("pointercancel", putBack);
  layer.addEventListener("click", (e) => { if (moved) { moved = false; e.preventDefault(); e.stopPropagation(); } }, true);
  layer.addEventListener("click", (e) => { if (bare && e.target === layer) finish(); });
  layer.addEventListener("dragstart", (e) => e.preventDefault());
  addEventListener("blur", (e) => { if (e.target !== window) return; putBack(); front = false; tone(); });
  addEventListener("focus", (e) => { if (e.target === window) { front = true; tone(); } });

  // ---------- menu and options ----------
  layer.addEventListener("contextmenu", (e) => {
    const c = cardOf(e.target), field = e.target.closest?.(FIELD); if (!c || !kit) return;
    if (field && (e.button !== 2 || field === had)) return;   // being written in: the menu of the text
    e.preventDefault(); e.stopPropagation(); putBack(); let x = e.clientX, y = e.clientY; if (e.button !== 2) { x = c.r.x + 24; y = c.r.y + 24; }   // the menu key
    menu(c, { x, y });
  });
  function menu({ id }, point) {
    const i = item(id); if (!i) return; const f = face(i);
    openMenu([
      ...(f?.options?.length ? [{ label: `Edit \u201c${f.name}\u201d\u2026`, run: () => choose(id) }] : []),
      ...(f?.sizes ?? []).map((s) => ({ label: kit.SIZE_NAME[s], on: s === i.size, run: () => resize(id, s) })), { label: "Remove Widget", run: () => remove(id) },
      ...(editing ? [] : [null, { label: "Edit Widgets\u2026", run: ask }]),
    ], point, nameOf(i));
  }
  let choosing = false, options = null;
  async function choose(id) {
    let m; try { m = await import("../widgets/options.js"); } catch (e) { console.error("widgets", e); return say("The options of this widget cannot be opened right now."); }
    const i = item(id), c = cards.get(id); if (!i || !c) return; options?.close?.(); choosing = true;
    try { options = m.openOptions(c.box, i, { save: (patch) => keep(id, { opt: { ...item(id)?.opt, ...patch } }), closed: () => { choosing = false; options = null; } }); }
    catch (e) { console.error("widgets", e); choosing = false; say("The options of this widget cannot be opened right now."); }
  }

  // ---------- editing ----------
  let editing = false, gallery = null, ending = false, turn = 0, wallTurn = 0, fade = null;
  const ask = () => call("widgets_edit", { on: true, place: "desk" }).catch(fail);
  /** The window lies over all programs now: the wallpaper is painted here, and they seem to step aside. */
  async function paint(mine) {
    const url = paper(wallTurn), im = new Image(); im.src = url; let ok = true; try { await im.decode(); } catch { ok = false; }
    if (mine !== turn) return; wall.style.backgroundImage = ok ? `url("${url}")` : "var(--paper, none)"; wall.hidden = false;
    fade?.cancel(); if (!calm.matches) fade = wall.animate({ opacity: [0, 1] }, { duration: 200, easing: "linear" });
  }
  async function edit(yes, place = "desk") {
    if (!yes) return shut(); if (editing) return;
    if (!active) return void call("widgets_edit", { on: false }).catch(() => {});
    editing = true; const mine = ++turn; root.classList.add("editing"); layer.hidden = false; for (const n of icons) n.inert = true; for (const c of cards.values()) c.w.node.inert = true;
    begun(); tone(); layer.focus({ preventScroll: true }); paint(mine);
    await start(); if (kit) await faces(); if (mine !== turn) return;
    try { const m = await import("../widgets/gallery.js"); if (mine === turn) gallery = m.openGallery(host, { place, add, say, done: finish, side: cover, column: !rects.some(below) }); }
    catch (e) { console.error("widgets", e); if (mine === turn) say("The widget gallery cannot be opened right now. Press Esc to finish."); }
  }
  const host = document.getElementById("gallery");
  host.addEventListener("widget-hover", ({ detail: d }) => { const p = d && editing && under(d.size, d); outline(p ? rectOf(here(), { size: d.size, ...p }) : null); });
  /** Done, Esc or a click beside the cards. The app lowers the window; the page is ready for that whatever it answers. */
  async function finish() { if (!editing || ending) return; ending = true; try { await call("widgets_edit", { on: false }); } catch (e) { fail(e); } ending = false; shut(); }
  function shut() {
    if (!editing) return; putBack(); editing = false; cover(false); const mine = ++turn; root.classList.remove("editing"); outline(null);
    const g = gallery; gallery = null; g?.close?.(); options?.close?.(); choosing = false;
    for (const n of icons) n.inert = false; for (const c of cards.values()) c.w.node.inert = false; layer.hidden = !cards.size; tone(); ended();
    const away = () => { if (mine === turn) { wall.hidden = true; wall.style.backgroundImage = ""; } }; fade?.cancel();
    if (wall.hidden || calm.matches) return away(); fade = wall.animate({ opacity: [1, 0] }, { duration: 200, easing: "linear", fill: "forwards" }); fade.finished.then(() => { away(); fade?.cancel(); }, () => {});
  }
  on("widgets-edit", (d) => { edit(!!d?.on, d?.place); });
  on("wallpaper-changed", () => { wallTurn++; if (editing) paint(turn); });

  // ---------- keys ----------
  addEventListener("keydown", (e) => { if (drag && e.key === "Escape") { e.preventDefault(); e.stopPropagation(); putBack(); } }, true);
  const WAY = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  addEventListener("keydown", (e) => {
    if (!editing || e.defaultPrevented || e.isComposing || menuOpen() || choosing) return; const field = e.target.closest?.(FIELD), c = cardOf(e.target);
    if (e.key === "Escape") { if (field && (field.value || field.isContentEditable)) return; e.preventDefault(); return void finish(); }
    if (!c || e.target !== c.box || e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
    if (WAY[e.key]) { e.preventDefault(); step(c.id, ...WAY[e.key]); } else if (e.key === "Delete") { e.preventDefault(); if (!e.repeat) remove(c.id); }
  });

  return { look, lay, shade, ask, edit, putBack, get ready() { return ready; }, get rects() { return rects; }, get editing() { return editing; }, get cards() { return cards; }, get places() { return at; }, add, items };
}

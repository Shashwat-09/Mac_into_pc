// Notification Center: the notifications of all apps, stacked by app, and the widgets of the place "side" under them. Free pieces of
// glass, no sheet.
import { iconUrl, live, noteIconUrl, sharp } from "../bridge.js";
import { look as readGround, words as inkOn } from "../desktop/shade.js";
import { act, close, el, hush, ic, KEEP, quiet, say, setText, why } from "./parts.js";

// The widgets come by themselves: one that is broken must not take the whole panel with it, and Control Center need not wait for them.
const code = () => Promise.all([import("../widgets/kit.js"), import("../widgets/store.js"), import("../widgets/all.js")]);
let ready = null;
/** Their list and their data, once for this page: what kit.js and store.js give. After a failure the next opening tries again. */
const gather = () => ready ??= code().then(async ([kit, store]) => { await Promise.all([kit.begin(), store.load()]); return { ...kit, ...store }; }).catch((e) => { ready = null; throw e; });
// Ahead of the first opening, so that it need not wait; the app tells of every change after that. The banner takes only the card from here.
if (document.getElementById("view")) gather().catch((e) => console.warn("widgets", e));
/** Longer than this the messages do not wait for the widgets. */
const WAIT = 80;
/** The window is as high as the view, and the options of a widget lie in it: so high it is at least while they are open. */
const OPTIONS = 460;
/** So far below the room of the list the screen goes on, and so much of the window is beside it at the right. */
const LOW = 14, BESIDE = 22;
/** What came since this was last looked at lies above the head, the rest under it. After a start the last ten minutes are new. */
let seen = Date.now() - 600_000;
/** So long the × of the head waits for the second press. */
const SURE = 4000;
const FIELD = 'input, textarea, select, [contenteditable]:not([contenteditable="false"])', CONTROL = `button, a[href], ${FIELD}, [tabindex="0"]`;

/** Cards at a time. */
const PAGE = 20;
/** Pieces of glass in view at a time, as many as glass.js draws. */
const PIECES = 32;
const MOVE = 240, EASE = "cubic-bezier(.2, .8, .2, 1)";
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const words = (d, o) => d.toLocaleDateString("en-US", o);

/** The notes as they lie on the screen: one list for each stack, the stack with the newest note first, newest on top. */
export function stacks(items, stacked) {
  const all = [...items].sort((a, b) => b.time - a.time || b.id - a.id);
  if (!stacked) return all.map((n) => [n]);
  const by = new Map();
  for (const n of all) by.get(n.app_id || n.app)?.push(n) ?? by.set(n.app_id || n.app, [n]);
  return [...by.values()];
}
/** Which of these pieces may be glass, so that no more than `most` are in view wherever a list `room` high is scrolled to.
 *  p: [{ top, bottom, small }] from top to bottom. The small ones (buttons) go without first. */
export function glassy(p, room, most = PIECES) {
  const yes = p.map(() => false);
  for (const small of [false, true]) p.forEach((a, i) => {
    if (!!a.small !== small) return;
    // It is fullest just when a piece comes in at the lower edge.
    const near = p.filter((b, j) => yes[j] && b.bottom >= a.top - room && b.top <= a.bottom + room);
    const full = [a, ...near].some(({ top: end }) => a.top <= end && a.bottom >= end - room && near.filter((c) => c.top <= end && c.bottom >= end - room).length >= most);
    yes[i] = !full;
  });
  return yes;
}
const hour = (d, h24) => h24 ? d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }) : d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
export function ago(time, h24, now = Date.now()) {
  const min = Math.floor((now - time) / 60000), d = new Date(time), days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(time).setHours(0, 0, 0, 0)) / 864e5);
  if (min < 1) return "now";
  if (min < 60) return `${min}m ago`;
  if (days < 1) return `${Math.floor(min / 60)}h ago`;
  return days === 1 ? `Yesterday, ${hour(d, h24)}` : words(d, days < 7 ? { weekday: "long" } : { month: "short", day: "numeric" });
}
const APP = "shell:AppsFolder\\";
/** The icon of an app as everywhere in Mac_into_pc, else the logo that came with its message, else a bell. Without a name Windows would give
 *  the icon of the folder of all apps. */
export function logo(app_id) {
  if (!app_id) return el("span", { class: "logo chip" }, ic("bell"));
  const img = el("img", { class: "logo tiled", alt: "", draggable: "false", src: iconUrl(APP + app_id, sharp(40)) });   // 40: .tiled in notes.css
  img.addEventListener("error", () => {
    if (!img.matches(".tiled")) return img.replaceWith(el("span", { class: "logo chip" }, ic("bell")));
    img.classList.remove("tiled"); img.src = noteIconUrl(app_id);
  });
  return img;
}
/** Mail programs send who wrote, the subject and the first words: the subject is bold too, as on the Mac. */
const MAIL = /outlook|communicationsapps/i;
function bodyOf(n) {
  const [first, ...rest] = MAIL.test(n.app_id) ? n.body.split("\n") : [];
  return rest.length ? [el("b", {}, first), "\n" + rest.join("\n")] : [n.body];
}
/** The words of a card and what shows only under the pointer (or with the keyboard on it): the time, and the capsule "Options" that
 *  unfolds a line of buttons, as on the Mac. The name of the app is there for screen readers only: its logo says it. Also for the banner.
 *  does: [[label, fn]]. The parts lie in a .card in a .list in .notes: the styles in notes.css begin there. */
export function cardOf(n, open, does) {
  const time = el("time", { class: "cap num" }), app = el("span", { class: "sr" }, n.app + ". ");
  const face = el("button", { class: "face", onclick: open }, logo(n.app_id),
    el("span", { class: "text" }, el("span", { class: "first" }, app, el("b", { class: "cut" }, n.title), time), ...(n.body ? [el("span", { class: "body" }, ...bodyOf(n))] : [])));
  const line = el("div", { class: "does", hidden: true }, ...does.map(([label, fn]) => el("button", { class: "btn", onclick: () => fn() }, label)));
  const more = el("button", { class: "opts", "aria-expanded": "false", "aria-label": `Options for ${n.title}`, onclick: () => fold(line.hidden) }, "Options", ic("chevron"));
  const fold = (yes) => { line.hidden = !yes; more.setAttribute("aria-expanded", String(yes)); };
  return { face, time, app, more, line, fold };
}
export const SETTINGS = ["Settings\u2026", "The settings could not open.", "launch", { target: "ms-settings:notifications" }];

export default async function notes(ctx) {
  const coming = gather().catch((e) => { console.warn("widgets", e); return null; });
  const [first, s, side] = await Promise.all([quiet("notes"), quiet("get_settings"), Promise.race([coming, new Promise((r) => setTimeout(r, WAIT))])]);
  let settings = s === KEEP ? { note_stacks: true } : s, access = first === KEEP ? "failed" : first.access, items = first === KEEP ? [] : first.items;
  let most = PAGE, shown = false, stopped = false, moving = 0, timer = 0, icons = iconUrl("");
  const since = seen;
  const open = new Set(), cards = new Map();
  const list = el("section", { class: "list", "aria-label": "Notifications" }), widgets = el("section", { class: "widgets", "aria-label": "Widgets" });
  const edit = el("button", { class: "capsule cell", "data-row": true, "data-key": "edit", onclick: () => act(edit, "The widgets cannot be edited right now. Try again.", "widgets_edit", { on: true, place: "side" }) }, "Edit Widgets");
  const node = el("div", { class: "notes" }, list, widgets, el("div", { class: "foot", "data-flip": "foot" }, edit, el("button", { class: "capsule cell disc", "data-row": true, "data-key": "close", "aria-label": "Close Notification Center", title: "Close", onclick: close }, ic("close"))));
  // popup.js takes a click beside the glass for one beside the panel. By the path: a widget may have changed what was pressed already.
  node.addEventListener("pointerdown", (e) => { if (e.composedPath().some((n) => n.matches?.(".flat, .oops"))) e.stopPropagation(); });

  // ---------- one card ----------
  // Made once for each note, so that its logo is not loaded again whenever another one comes or goes.
  function make(n) {
    const open = async () => {
      if (card.under) return spread(card.under);
      if (await act(card.face, "This notification could not be opened.", "note_open", { id: n.id })) close();
    };
    const x = el("button", { class: "x" }, ic("close")), parts = cardOf(n, open, [["Open", open], ["Clear", () => x.click()], [SETTINGS[0], async () => { if (await act(card.face, ...SETTINGS.slice(1))) close(); }]]);
    const card = { n, x, ...parts, node: el("div", { class: "card cell", "data-flip": "n" + n.id }, parts.face, x, parts.more, parts.line), under: null };
    card.face.dataset.row = ""; card.face.dataset.key = "n" + n.id;
    x.addEventListener("click", () => clear(card.node, card.face, card.under ? "notes_clear" : "note_clear", card.under ? { app_id: n.app_id } : { id: n.id }, card.under ?? [n]));
    return card;
  }
  /** pile: all notes of the stack this card lies on, or null when it lies alone. */
  function dress(card, pile) {
    const { n, face, x } = card, what = pile ? `Clear all from ${n.app}` : "Clear";
    card.under = pile; card.more.hidden = !!pile; if (pile) card.fold(false);
    setText(card.app, pile ? `${n.app}, ${pile.length} notifications. ` : n.app + ". ");
    if (pile) face.setAttribute("aria-expanded", "false"); else face.removeAttribute("aria-expanded");
    x.setAttribute("aria-label", what); x.title = what;
    setText(card.time, ago(n.time, settings.clock24));
    return card.node;
  }
  const keyOf = (n) => n.app_id || n.app;
  function spread(pile) { open.add(keyOf(pile[0])); render(); }
  function fold(pile) { open.delete(keyOf(pile[0])); render(); cards.get(pile[0].id)?.face.focus({ focusVisible: false }); }

  /** gone: the notes that are no longer there once it worked. */
  async function clear(what, anchor, name, args, gone) {
    const fade = still() ? null : what.animate([{ opacity: 1 }, { opacity: 0, transform: "translateX(40px)" }], { duration: 160, easing: "ease-in", fill: "forwards" });
    if (fade) { follow(160); await fade.finished.catch(() => {}); }
    if (stopped) return;
    const ok = await act(anchor, "This could not be cleared. Try again.", name, args);
    fade?.cancel();
    if (stopped) return;
    if (ok) take({ access, items: items.filter((n) => !gone.some((g) => g.id === n.id)) }); else ctx.move();
  }

  // ---------- the list ----------
  // The head of the list and the × beside it. The first press turns the × into "Clear All", the second one clears.
  const told = el("span", { class: "sr", role: "status" }), all = el("button", { class: "capsule cell disc", "data-row": true, "data-key": "clear", title: "Clear All", onclick: () => { if (!sure) return arm(true); arm(false); clear(list, all, "notes_clear", { app_id: null }, items); } }, ic("close"), el("span", {}, "Clear All"));
  let sure = 0;
  function arm(yes) {
    clearTimeout(sure); sure = yes ? setTimeout(() => arm(false), SURE) : 0;
    all.classList.toggle("sure", yes); all.setAttribute("aria-label", "Clear All Notifications"); setText(told, yes ? "Press again to clear all notifications." : ""); if (shown) ctx.draw();
  }
  arm(false);
  all.addEventListener("blur", () => { if (sure) arm(false); });
  const head = el("div", { class: "bar head", "data-flip": "head" }, el("h2", { class: "on-wall cut" }, "Notification Center"), told, all);

  const capsule = (label, props, ...kids) => el("button", { class: "capsule cell", "data-row": true, ...props }, ...(kids.length ? kids : [label]));
  function card(title, text, label, go) {
    const b = el("button", { class: "btn main", "data-row": true, "data-key": "ask", onclick: () => go(b) }, label);
    return el("div", { class: "card cell ask-card", "data-flip": "ask" }, el("span", { class: "logo chip" }, ic("bell")), el("div", { class: "text" }, el("b", {}, title), el("p", {}, text), b));
  }
  async function ask(b) {
    b.disabled = true;
    const got = await quiet("notes_ask");
    b.disabled = false;
    if (stopped) return;
    if (got === KEEP || got === "ask") { await act(b, "Windows did not answer. Open its settings.", "launch", { target: "ms-settings:privacy-notifications" }); return; }
    again();
  }
  async function again() { const v = await quiet("notes"); if (v !== KEEP && !stopped) take(v); }
  const windows = async (b) => { if (await act(b, "The settings could not open.", "launch", { target: "ms-settings:privacy-notifications" })) close(); };

  /** The card of a note, made anew when a program has changed its words. */
  function of(n) {
    const c = cards.get(n.id); if (c && c.n.title === n.title && c.n.body === n.body && c.n.app_id === n.app_id) { c.n = n; return c; }
    const card = make(n); cards.set(n.id, card); return card;
  }
  function rows() {
    if (access === "ask") return [card("Allow Notifications", "Mac_into_pc shows the notifications of all your apps here. They stay on this PC.", "Allow…", ask)];
    if (access === "denied") return [card("Notifications Are Off", "Windows does not let Mac_into_pc read them. Turn on notification access in the privacy settings.", "Open Settings…", windows)];
    if (access !== "allowed") return [card("Notifications Did Not Load", "Windows did not answer.", "Try Again", again)];
    // Without any the widgets begin at the top. The sentence is seen only when there are none of those either.
    if (!items.length) return [el("p", { class: "empty on-wall", "data-flip": "empty" }, "No Notifications")];
    const all = stacks(items, settings.note_stacks), old = all.filter((p) => p[0].time <= since), fresh = old.length ? all.filter((p) => p[0].time > since) : [], out = [], piles = [...fresh, ...(old.length ? old : all)];
    let left = most, hidden = 0;
    for (const [i, pile] of piles.entries()) {
      if (i === fresh.length) out.push(head);
      if (!left) { hidden += pile.length; continue; }
      const key = keyOf(pile[0]);
      if (pile.length === 1) { out.push(dress(of(pile[0]), null)); left--; continue; }
      if (!open.has(key)) {
        out.push(el("div", { class: pile.length > 2 ? "pile deep" : "pile" }, dress(of(pile[0]), pile), el("i"), ...(pile.length > 2 ? [el("i")] : []))); left--;
        continue;
      }
      const some = pile.slice(0, left);
      left -= some.length; hidden += pile.length - some.length;
      const less = capsule("Show Less", { "data-key": "less" + key, "aria-expanded": "true", onclick: () => fold(pile) });
      const x = capsule("", { class: "capsule cell disc", "data-key": "all" + key, "aria-label": `Clear all from ${pile[0].app}`, title: `Clear all from ${pile[0].app}`, onclick: (e) => clear(box, e.currentTarget, "notes_clear", { app_id: pile[0].app_id }, pile) }, ic("close"));
      const box = el("div", { class: "open", role: "group", "aria-label": pile[0].app }, el("div", { class: "bar", "data-flip": "bar" + key }, el("h2", { class: "on-wall cut" }, pile[0].app), less, x), ...some.map((n) => dress(of(n), null)));
      out.push(box);
    }
    if (hidden) out.push(el("div", { class: "bar end", "data-flip": "end" }, capsule("Show More", { "data-key": "more", onclick: () => { most += PAGE; render(); } })));
    return out;
  }

  const flips = () => new Map([...node.querySelectorAll("[data-flip]")].map((n) => { const { left, top } = n.getBoundingClientRect(); return [n.dataset.flip, { left, top }]; }));
  function render() {
    const before = shown ? flips() : null, a = document.activeElement;
    const faces = [...list.querySelectorAll(".face")], had = list.contains(a) ? { key: a.dataset.key, i: faces.indexOf(a.closest(".card")?.querySelector(".face")) } : null;
    const known = new Set(items.map((n) => n.id));
    list.replaceChildren(...rows());
    for (const id of cards.keys()) if (!known.has(id)) cards.delete(id);
    if (had) {
      const now = [...list.querySelectorAll(".face")];
      // A button of a card that stays keeps the keyboard: Enter must not open the note because another one came.
      ((list.contains(a) && a.getClientRects().length ? a : null) ?? list.querySelector(`[data-key="${CSS.escape(had.key ?? "")}"]`) ?? now[Math.min(Math.max(had.i, 0), now.length - 1)] ?? widgets.querySelector("[data-row]") ?? edit).focus({ preventScroll: true });
    }
    share();
    if (before && !still()) glide(before);
    edges(); ctx.draw(); ink();
  }
  // By the layout, not by what is on the screen: cards may still be gliding.
  const topOf = (n) => { let y = 0; for (; n; n = n.offsetParent) y += n.offsetTop; return y; };
  function share() {
    const all = [...node.querySelectorAll(".card, .capsule")], yes = glassy(all.map((n) => { const top = topOf(n); return { top, bottom: top + n.offsetHeight, small: n.matches(".capsule") }; }), ctx.room);
    all.forEach((n, i) => { n.classList.toggle("cell", yes[i]); n.classList.toggle("flat", !yes[i]); });
  }
  /** Heads stand straight on what is behind the panel: white with as much shadow as that takes, or dark on a bright ground. */
  let ground = false;
  function ink() {
    list.querySelector(".empty")?.classList.toggle("sr", !!widgets.querySelector(".seat"));
    const heads = [...node.querySelectorAll(".on-wall")]; if (!heads.length) return;
    const { dark, halo } = inkOn(ground ? heads.map((n) => { const { x, y, width, height } = n.getBoundingClientRect(); return [x, y, width, height]; }) : [], true);
    node.classList.toggle("bright", dark); heads.forEach((n, i) => n.style.setProperty("--halo", halo[i] ?? 1));
  }
  (async () => {
    const o = live ? await quiet("panel_current") : null, g = o === KEEP ? null : o?.glass;
    if (live && !g) return;   // nobody knows what is behind: the full shadow
    ground = await readGround(g ? `http://vt.localhost/backdrop?v=${g.v}` : "/__wall.jpg", g); if (!stopped) ink();
  })();
  /** Everything slides from where it was; the cards of a stack come out from under its top card. */
  let gliding = [];
  function glide(before) {
    for (const a of gliding) a.cancel();   // or their way so far would count twice
    gliding = [];
    for (const n of node.querySelectorAll("[data-flip]")) {
      const { left, top } = n.getBoundingClientRect(), was = before.get(n.dataset.flip), lid = n.closest(".open")?.querySelector(".card");
      const from = was ?? (lid && before.get(lid.dataset.flip)) ?? { left, top: top - 16 }, there = was != null, x = from.left - left, y = from.top - top;
      if (there && Math.abs(x) < 1 && Math.abs(y) < 1) continue;
      gliding.push(n.animate([{ transform: `translate(${x}px, ${y}px)`, opacity: there ? 1 : 0 }, { opacity: 1, offset: .7 }, { transform: "none", opacity: 1 }], { duration: MOVE, easing: EASE }));
    }
    follow(MOVE);
    Promise.allSettled(gliding.map((a) => a.finished)).then(() => { if (!stopped) { ctx.move(); ink(); } }); // the last word: a slow frame may come after follow()
  }
  /** The glass goes along while something moves. */
  function follow(ms) {
    const end = performance.now() + ms + 40;
    cancelAnimationFrame(moving);
    const step = () => { ctx.move(); if (performance.now() < end && !stopped) moving = requestAnimationFrame(step); };
    moving = requestAnimationFrame(step);
  }
  function take(v) {
    if (v.access === access && JSON.stringify(v.items) === JSON.stringify(items)) { if (v.access === "allowed") return; }
    access = v.access; items = v.items;
    render();
  }

  // ---------- widgets ----------
  let store = null, unhear = null, order = "";
  const seats = new Map();    // id -> { w: what mount() gave, seat, late }
  const wished = new Map();   // id -> the item as it was last saved here, while the answer is on its way: newer than what the list says
  const newest = (i) => wished.has(i.id) ? { ...i, opt: wished.get(i.id).opt } : i;
  const typing = (box) => box.contains(document.activeElement) && document.activeElement.matches(FIELD);

  function join(s) {
    if (!s) { if (!widgets.firstChild) widgets.append(el("p", { class: "empty flat" }, "Widgets Did Not Load")); return; }
    store = s; unhear = store.changed(arrange); arrange();
  }
  /** A sentence about one widget stands under its pair, or its neighbour would jump. */
  function tellBy(id, text) {
    const seat = seats.get(id)?.seat;
    if (!seat || stopped) return;
    const next = seat.nextElementSibling;
    say(next?.matches(".seat") && next.offsetTop === seat.offsetTop ? next : seat, text);
  }
  /** Fails when it was not kept. Works after the view is gone too: a folder is chosen in a window of Windows, which closes the panel. */
  async function keep(id, patch, size) {
    const old = wished.get(id) ?? store.get(id);
    if (!old) throw "This widget is not there any more.";
    const item = { ...old, ...(size ? { size } : {}), opt: { ...old.opt, ...patch } };
    wished.set(id, item);
    try { await store.save(item); } finally { if (wished.get(id) === item) wished.delete(id); }
  }
  /** For the card: true when it was kept, else false. A note says by itself that its words are not saved yet: no second sentence for those. */
  const save = (id, patch) => keep(id, patch).then(() => true, (e) => { if (!("text" in patch)) tellBy(id, why(e, "This could not be saved. Try again.")); return false; });
  /** What is written in a widget stays until the keyboard leaves it; what else it held gets the keyboard back. */
  function put(s, item) {
    const { w, seat } = s, a = document.activeElement, inside = seat.contains(a) && a !== w.node;
    s.late = typing(seat) && item.size === w.item.size;
    if (s.late) return;
    const at = inside ? [...w.node.querySelectorAll(CONTROL)].indexOf(a) : -1;
    if (inside && a.matches(FIELD)) { a.blur(); item = newest(item); }   // it saves its last words now
    w.set(item); seat.dataset.size = item.size; reach(w.node);
    if (inside && !seat.contains(document.activeElement)) (w.node.querySelectorAll(CONTROL)[at] ?? w.node).focus({ preventScroll: true, focusVisible: false });
  }
  /** Tab stops at the things in a widget, or at the widget when it has none. The arrows go from card to card. */
  const reach = (card) => { card.tabIndex = card.querySelector(CONTROL) ? -1 : 0; };
  function seatOf(item) {
    const w = store.mount(item, { side: true, save, say: (text) => tellBy(item.id, text), options: choose }), seat = el("div", { class: "seat flat", "data-size": item.size, "data-flip": "w" + item.id }, w.node);
    w.node.dataset.row = ""; w.node.dataset.key = "w" + item.id; reach(w.node); w.node.addEventListener("parts", () => reach(w.node));
    return { w, seat, late: false };
  }
  /** The list has changed, here or on the desktop: what is there stays as it is and only goes to its new place. */
  function arrange() {
    const items = store.list("side").map(newest), now = JSON.stringify(items.map((i) => [i.id, i.kind, i.size]));
    if (now === order) { for (const i of items) put(seats.get(i.id), i); return; }
    order = now; hush();
    const before = shown ? flips() : null, a = document.activeElement, lost = [...widgets.children].findIndex((n) => n.contains(a));
    const gone = [...seats].filter(([id, s]) => !items.some((i) => i.id === id && i.kind === s.w.item.kind));
    const places = shown && !still() ? gone.map(([, { seat }]) => [seat.offsetLeft, seat.offsetTop]) : [];
    for (const [id, s] of gone) { if (options?.id === id) options.close(); s.w.stop(); seats.delete(id); }
    for (const i of items) seats.has(i.id) ? put(seats.get(i.id), i) : seats.set(i.id, seatOf(i));
    const all = items.map((i) => seats.get(i.id).seat);
    if (places.length) gone.forEach(([, { seat }], n) => leave(seat, places[n])); else for (const [, { seat }] of gone) seat.remove();
    // From the one that has the keyboard outwards: a node that is moved in the page loses it.
    const k = Math.max(0, all.findIndex((n) => n.contains(document.activeElement)));
    if (all[k] && !all[k].isConnected) widgets.prepend(all[k]);
    for (let n = k - 1; n >= 0; n--) if (all[n].nextElementSibling !== all[n + 1]) all[n + 1].before(all[n]);
    for (let n = k + 1; n < all.length; n++) if (all[n - 1].nextElementSibling !== all[n]) all[n - 1].after(all[n]);
    if (lost >= 0 && !widgets.contains(document.activeElement)) (all[Math.min(lost, all.length - 1)]?.firstChild ?? edit).focus({ preventScroll: true });
    share();
    if (before && !still()) glide(before);
    edges(); ctx.draw(); ink();
  }
  /** Fades where it was, out of the way of the others. */
  function leave(seat, [left, top]) {
    delete seat.dataset.flip; delete seat.firstChild.dataset.row; seat.inert = true; seat.classList.add("gone");
    Object.assign(seat.style, { left: left + "px", top: top + "px" }); widgets.append(seat);
    seat.animate([{ opacity: 1 }, { opacity: 0, transform: "scale(.94)" }], { duration: 160, easing: "ease-in", fill: "forwards" }).finished.finally(() => seat.remove()).catch(() => {});
  }

  // ---------- the menu of a card, and its options ----------
  const ends = new AbortController(), { signal } = ends;
  let menus = null, options = null, busy = false, shut = false, had = null;
  // A press or a key that closes a menu or the options does only that. It is noted here first: when the panel hears it they are gone.
  for (const type of ["pointerdown", "keydown"]) addEventListener(type, () => { busy = !!options || !!menus?.menuOpen(); had = document.activeElement; }, { capture: true, signal });
  document.addEventListener("pointerdown", (e) => { if (busy) e.stopPropagation(); }, { signal });
  // The click that such a press ends in would still open or clear a message.
  addEventListener("pointerdown", (e) => { shut = busy && !e.target.closest?.(".pop-menu, .w-opts"); }, { capture: true, signal });
  addEventListener("click", (e) => { if (shut && e.detail) { e.stopPropagation(); e.preventDefault(); } shut = false; }, { capture: true, signal });
  const placed = (m) => { m.page.low = () => Math.min(innerHeight, ctx.room + LOW); m.page.right = () => innerWidth - BESIDE; return m; };
  widgets.addEventListener("contextmenu", async (e) => {
    const seat = e.target.closest(".seat"), field = e.target.closest(FIELD), key = e.button !== 2;
    if (!seat || seat.inert) return;
    if (field && (key || field === had)) { e.stopPropagation(); return; }   // being written in: the menu of the text
    e.preventDefault();
    const id = seat.dataset.flip.slice(1), r = seat.getBoundingClientRect(), at = key ? { x: r.left + 24, y: r.top + 24 } : { x: e.clientX, y: e.clientY };
    try { menus ??= placed(await import("../finder/menu.js")); } catch (x) { console.error("widgets", x); return; }
    const i = store.get(id), face = i && store.kinds.get(i.kind);
    if (stopped || !i) return;
    const does = (f, sentence) => async () => { try { await f(); } catch (x) { tellBy(id, why(x, sentence)); } };
    menus.openMenu([...(face?.options?.length ? [{ label: `Edit \u201c${face.name}\u201d\u2026`, run: () => choose(id) }] : []),
      ...(face?.sizes ?? []).map((s) => ({ label: store.SIZE_NAME[s], on: s === i.size, run: does(() => s !== i.size && keep(id, {}, s), "The size could not be changed. Try again.") })),
      { label: "Remove Widget", run: does(() => store.remove(id), "The widget could not be removed. Try again.") }, null, { label: "Edit Widgets\u2026", run: () => edit.click() }], at, face?.name ?? "Widget");
  });
  async function choose(id) {
    const no = "The options of this widget cannot be opened right now.";
    let m; try { [m, menus] = await Promise.all([import("../widgets/options.js"), import("../finder/menu.js")]); placed(menus); } catch (e) { console.error("widgets", e); return tellBy(id, no); }
    const i = store.get(id), seat = seats.get(id)?.seat;
    if (stopped || !i || !seat) return;
    options?.close();
    node.style.minHeight = OPTIONS + "px"; seat.scrollIntoView({ block: "nearest" });
    const closed = () => { options = null; node.style.minHeight = ""; };
    try { options = { id, ...m.openOptions(seat, newest(i), { save: (patch) => keep(id, patch), closed }) }; } catch (e) { console.error("widgets", e); closed(); tellBy(id, no); }
  }
  widgets.addEventListener("focusout", (e) => {
    for (const [id, s] of seats) if (s.late && !s.seat.contains(e.relatedTarget)) { s.late = false; const i = store.get(id); if (i && !stopped) put(s, newest(i)); }
  });
  // The panel takes Esc for "close" and the arrows for "next card". In a field they belong to the field, and Esc leaves it.
  widgets.addEventListener("keydown", (e) => {
    const seat = e.target.closest(".seat"), card = seat?.firstChild;
    if (!card) return;
    if (e.target.matches(FIELD)) {
      e.stopPropagation();
      if (e.key === "Escape" && !e.isComposing) { e.preventDefault(); if (typing(seat) || !seat.contains(document.activeElement)) card.focus(); }
    } else if (e.target === card) { if (e.key === "Enter" && !e.repeat) [...card.children].find((n) => n.matches("button") && n.offsetWidth >= card.clientWidth && n.offsetHeight >= card.clientHeight)?.click(); }   // a card that is one button
    else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && !e.defaultPrevented) {
      const rows = [...node.querySelectorAll("[data-row]")], to = rows[rows.indexOf(card) + (e.key === "ArrowDown" ? 1 : -1)];
      e.preventDefault(); e.stopPropagation(); to?.focus();
    }
  });

  const tell = () => { for (const c of cards.values()) setText(c.time, ago(c.n.time, settings.clock24)); };
  // "5m ago" counts on at the full minute, and only while someone can see it.
  function plan() { clearTimeout(timer); if (!stopped && !document.hidden) { tell(); timer = setTimeout(plan, 60050 - Date.now() % 60000); } }
  document.addEventListener("visibilitychange", plan);

  // ---------- scrolling ----------
  const root = () => node.parentElement;
  function edges() {
    const r = root(), sheet = r?.closest(".sheet");
    if (!sheet) return;
    // By the height of the list, not by scrollHeight: what glides or fades away still counts there, and nothing tells of its end.
    const high = node.offsetHeight + parseFloat(getComputedStyle(r).paddingTop) + parseFloat(getComputedStyle(r).paddingBottom);
    sheet.classList.toggle("more-up", r.scrollTop > 1); sheet.classList.toggle("more-down", high - r.clientHeight - r.scrollTop > 1);
  }
  const scrolled = (e) => { if (e.target === root()) { ctx.move(); edges(); ink(); } };
  document.addEventListener("scroll", scrolled, true);
  // Also hears of a sentence that comes and goes in a card.
  const sizes = new ResizeObserver(() => { share(); edges(); ctx.draw(); });
  sizes.observe(node);

  render(); if (side) join(side); else coming.then((s) => { if (!stopped) join(s); });
  plan();
  shown = true;
  return {
    node, loose: true, width: 344,
    keys(e) {
      if (busy) return true;
      if (e.key !== "Delete" || e.repeat) return false;
      const x = document.activeElement?.closest(".card")?.querySelector(".x");
      x?.click();
      return !!x;
    },
    stop() {
      options?.close(); if (menus?.menuOpen()) menus.closeMenu(false);
      stopped = true; ends.abort(); clearTimeout(sure); seen = Date.now();
      unhear?.(); for (const { w } of seats.values()) w.stop();
      clearTimeout(timer); cancelAnimationFrame(moving); sizes.disconnect();
      document.removeEventListener("visibilitychange", plan); document.removeEventListener("scroll", scrolled, true);
      root()?.closest(".sheet")?.classList.remove("more-up", "more-down");
    },
    events: {
      "notes-changed": take,
      "settings-changed": (s) => { settings = s; const i = iconUrl(""); if (live && i !== icons) { icons = i; cards.clear(); } render(); tell(); },   // icons in another style
    },
  };
}

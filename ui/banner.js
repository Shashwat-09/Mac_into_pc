// The banner of a new notification. Its window never takes the focus, so everything here is for the mouse; the list has the keys.
import { keepDressing, live } from "./bridge.js";
import { mockGlass, popup } from "./popup.js";
import { act, close, el, hush, ic, KEEP, listen, quiet, setText } from "./panel/parts.js";
import { cardOf, SETTINGS } from "./panel/notes.js";

const STAYS = 5000, AFTER = 2000, OUT = 250;
/** Thrown out: this far, or this fast (css px, px per ms). */
const FAR = 90, FAST = .5;
const html = document.documentElement, sheet = document.getElementById("sheet"), card = document.getElementById("card");
html.dataset.theme ??= "dark"; html.dataset.skin ??= "glass"; // until dress() gets through
const pop = popup(sheet, { width: 344, dressed: keepDressing(), radius: 20 });

let timer = 0, note = null, over = false, busy = false, turn = 0;
const wait = (ms) => { clearTimeout(timer); if (note && !over && !busy) timer = setTimeout(leave, ms); };

/** Out to the right, then the window goes, unless a newer note has come in meanwhile: closing would take that one away. */
function leave() {
  clearTimeout(timer);
  const mine = ++turn, id = note?.id;
  note = null;
  sheet.classList.remove("held"); sheet.style.transform = "";
  sheet.classList.add("away");
  setTimeout(async () => {
    if (mine !== turn) return;
    const now = await quiet("banner_current");
    if (mine !== turn) return;
    if (now !== KEEP && now?.note && now.note.id !== id) show(now); else close();
  }, OUT);
}

/** Something the user asked for from here. When it worked the banner has done its work. */
async function ask(at, ...what) {
  if (!note || busy) return;
  const mine = turn;
  busy = true; clearTimeout(timer);
  const ok = await act(at, ...what);
  busy = false;
  if (mine !== turn) return;
  if (ok) leave(); else wait(STAYS);
}

function show(o) {
  turn++;
  clearTimeout(timer); hush();
  note = o.note; busy = false; over = sheet.matches(":hover");
  sheet.classList.remove("held"); sheet.style.transform = "";
  const { id } = note, go = (...what) => () => ask(card.querySelector(".face"), ...what), open = go("This notification could not be opened.", "note_open", { id });   // a sentence stands under the words, not between the buttons
  const { face, time, app, more, line } = cardOf(note, open, [["Open", open], ["Clear", go("This could not be cleared. Try again.", "note_clear", { id })], [SETTINGS[0], go(...SETTINGS.slice(1))]]);
  setText(time, "now");
  if (o.more > 0) app.append(`${o.more} more in Notification Center. `);
  sheet.classList.toggle("more", o.more > 0);
  card.replaceChildren(face, el("button", { class: "x", "aria-label": "Close", title: "Close", onclick: leave }, ic("close")), more, line);
  pop.show(o);
  wait(STAYS);
}
function hide() { turn++; note = null; clearTimeout(timer); hush(); pop.hide(); }

sheet.addEventListener("pointerenter", () => { over = true; clearTimeout(timer); });
sheet.addEventListener("pointerleave", () => { over = false; if (!drag) wait(AFTER); });

// ---------- throw it out ----------
let drag = null;
sheet.addEventListener("pointerdown", (e) => { if (e.button === 0 && note && !e.target.closest(".x, .opts, .does")) drag = { id: e.pointerId, x: e.clientX, at: e.clientX, t: e.timeStamp, speed: 0, moved: false }; });
addEventListener("pointermove", (e) => {
  if (!drag || e.pointerId !== drag.id) return;
  const dx = e.clientX - drag.x;
  if (!drag.moved && Math.abs(dx) < 5) return;
  if (!drag.moved) { drag.moved = true; try { sheet.setPointerCapture(e.pointerId); } catch { /* the pointer is already gone */ } }
  const ms = e.timeStamp - drag.t;
  if (ms > 0) [drag.speed, drag.at, drag.t] = [(e.clientX - drag.at) / ms, e.clientX, e.timeStamp];
  sheet.classList.add("held");
  sheet.style.transform = `translateX(${dx > 0 ? dx : dx / 6}px)`; // to the left it only gives a little
});
const drop = (e) => {
  if (!drag || e.pointerId !== drag.id) return;
  const { moved, x, speed } = drag, dx = e.clientX - x;
  drag = null;
  if (!moved) return;
  addEventListener("click", (c) => { c.stopPropagation(); c.preventDefault(); }, { capture: true, once: true }); // this was no click
  setTimeout(() => dispatchEvent(new Event("click")), 0);
  if (!note) return;
  if (e.type === "pointerup" && (dx > FAR || (dx > 10 && speed > FAST))) return leave();
  sheet.classList.remove("held"); sheet.style.transform = "";
  wait(AFTER);
};
addEventListener("pointerup", drop); addEventListener("pointercancel", drop);
document.addEventListener("contextmenu", (e) => e.preventDefault());

let heard = 0;
const opened = (o) => { heard++; if (o?.view !== null && o?.note) show(o); else hide(); };
const hearing = listen("note-banner", opened);
// Opened before this page could hear it: ask once, unless an event came first.
if (live) hearing.then(() => quiet("banner_current")).then((o) => { if (!heard && o !== KEEP && o?.note) opened(o); });
else Promise.all([mockGlass(sheet), quiet("banner_current")]).then(([glass, o]) => { if (!heard) show({ ...o, glass }); });

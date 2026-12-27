// What the lock rests on, in a file of its own that needs nothing but the bridge: whatever breaks elsewhere, the desktop stays
// covered, Rust hears that this page lives (4 s of silence and Windows locks), and the first key arrives.
import { call, on, live } from "../bridge.js";

const root = document.documentElement;
// Rust gives the screen saver a style sheet that hides the pointer, and the lock screen none. So the page knows which of them it
// is before anybody can see it, and is never see-through as a lock screen.
if (new URLSearchParams(location.search).get("mode") === "lock" || (live && !document.adoptedStyleSheets.length)) root.classList.add("lock");

export const say = async (what, more) => { try { await call("lock_do", { what, ...more }); return true; } catch (e) { console.warn("lock_do", what, e); return false; } };
on("saver-ping", () => { say("alive"); });

let st = { on: false, mode: "saver", ask: "" };
const locks = () => st.on && st.mode === "lock";

// ---------- what the user does
const AGAIN = 1050, SOFT = 400, CLEAR = 16;   // ms, ms, pixels
let sent = -1e9, fined = -1e9, owed = 0, since = 0, last = 0, from = null, near = 0, spent = false, hide = 0;

/** It meant nothing. Rust must hear that within a second of the input, or it takes this page for dead. */
function fine() {
  if (owed || !locks()) return;
  const left = fined + SOFT - performance.now(), tell = () => { owed = 0; fined = performance.now(); if (locks()) say("fine"); };
  if (left > 0) owed = setTimeout(tell, left); else tell();
}
/** Which key it was is nobody's business: it is neither kept nor passed on. */
async function key() {
  const now = performance.now();
  // While Windows is asked a further key says nothing new. In a safe run the second one ends the screen.
  if ((st.ask === "asking" || st.ask === "locking") && !st.safe && !st.stuck || now - sent < AGAIN) return fine();
  sent = now;
  if (!await say("key")) sent = -1e9;
}
const signin = () => { if (performance.now() - sent > 300) { sent = performance.now(); say("windows"); } };

/** The way to a button is no wish to sign in: how far is it to the nearest one? */
function far(e) {
  let d = Infinity;
  for (const b of document.querySelectorAll("#music, #signin")) {
    const r = b.getBoundingClientRect();
    if (r.width) d = Math.min(d, Math.hypot(Math.max(r.left - e.clientX, 0, e.clientX - r.right), Math.max(r.top - e.clientY, 0, e.clientY - r.bottom)));
  }
  return d;
}
const stop = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
addEventListener("keydown", (e) => {
  if (st.mode !== "lock") return;
  stop(e);
  if (e.repeat || !st.on) return fine();
  const b = document.getElementById("signin");
  if (b && document.activeElement === b && st.ask !== "locking" && (e.key === "Enter" || e.key === " ")) return signin();
  if (e.key === "Tab" && b?.getClientRects().length && (st.ask === "asking" || st.ask === "refused")) { b.focus(); return fine(); }
  key();
}, true);
addEventListener("pointerdown", (e) => {
  if (st.mode !== "lock") return;
  if (e.target.closest?.("#signin") && e.button === 0) return fine();   // its click follows
  if (e.target.closest?.("#music") || performance.now() - since < 500) return fine();   // the second half of the double click that opened this
  key();
}, true);
// Letting go is input as well, and Rust waits for an answer to it.
for (const n of ["pointerup", "pointercancel", "keyup"]) addEventListener(n, () => { if (st.mode === "lock") fine(); }, true);
addEventListener("click", (e) => { if (st.mode === "lock" && e.target.closest?.("#signin")) signin(); }, true);
addEventListener("wheel", () => { if (st.mode === "lock") st.here ? fine() : key(); }, { passive: true, capture: true });
addEventListener("pointermove", (e) => {
  if (st.mode !== "lock") return;
  root.classList.add("points"); clearTimeout(hide); hide = setTimeout(() => root.classList.remove("points"), 3000);
  const now = performance.now();
  if (now - last > 500) { from = null; spent = false; }   // the hand had rested
  last = now;
  if (st.here || spent || now - since < 1000) return fine();
  const d = far(e);
  if (!from) { from = [e.screenX, e.screenY]; near = d; }
  if (Math.hypot(e.screenX - from[0], e.screenY - from[1]) < CLEAR || (d < Infinity && d <= near + 24)) { near = Math.min(near, d); return fine(); }
  spent = true; key();
}, true);

/** Every new state goes through here before the rest of the page sees it. */
export function told(v) {
  const was = st; st = v;
  root.classList.toggle("lock", v.mode === "lock");
  if (v.mode === "lock" && document.adoptedStyleSheets.length) document.adoptedStyleSheets = [];   // it was the screen saver: now the pointer is needed
  if (v.on && !(was.on && was.mode === v.mode)) {
    since = performance.now(); sent = -1e9; from = null;
    // Says to Rust that the cover is painted.
    if (v.mode === "lock") requestAnimationFrame(() => requestAnimationFrame(() => say("alive")));
  }
  if (v.ask !== was.ask) sent = -1e9;
}

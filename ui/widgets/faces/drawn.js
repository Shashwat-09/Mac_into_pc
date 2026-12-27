// The kinds that the app draws itself (app/src/native/cards): one drawing for the desktop, the gallery and Notification Center. The page only
// shows the picture and lays a button over whatever can be pressed; what a press does is known there too.
import { call, on } from "../../bridge.js";
import { el, data } from "../kit.js";

const LONGEST = 0x7fffffff, AGAIN = 30_000, live = new Set();   // live: cards that are drawn again when the PC changes its look
let hearing = false; const hear = () => { if (hearing) return; hearing = true; on("look-changed", () => { for (const f of [...live]) f(); }); };

/** The quiet colours of soft.rs. The one in `start` is also the first choice in the drawing itself. */
export const COLOURS = [["paper", "Paper"], ["rose", "Rose"], ["sage", "Sage"], ["sky", "Sky"], ["lilac", "Lilac"], ["night", "Night"], ["plain", "Like the Other Widgets"]];
export const colour = { key: "colour", label: "Color", type: "choice", choices: COLOURS };

/** more: { start, options, song: drawn again when the song changes, weather: when the weather does }. */
export const drawn = (kind, name, says, sizes, more = {}) => ({ kind, name, says, sizes, ...more, make: (ctx) => make(ctx, more) });

function make(ctx, { start, song, weather }) {
  const img = el("img", { class: "w-drawn", alt: "", draggable: "false" }), over = el("div", { class: "w-over" });
  let turn = 0, timer = 0, gone = false, waits = false, mono = ctx.node.classList.contains("mono"), was = "", heard = "";
  async function show() {
    clearTimeout(timer); if (gone || !(data.seen || ctx.preview)) return;
    const my = ++turn; let a;
    try { a = await call("widget_card", { item: { id: ctx.id, kind: ctx.node.dataset.kind, size: ctx.size, place: "desk", x: 0, y: 0, opt: ctx.opt }, mono, scale: devicePixelRatio, sample: ctx.preview }); }
    catch (e) { if (!gone && my === turn && !img.src) over.replaceChildren(el("p", { class: "w-none" }, "This widget cannot be shown right now.")); return void later(my); }
    if (gone || my !== turn || !a) return;
    const next = new Image(); next.src = a.image; try { await next.decode(); } catch { return void later(my); } if (gone || my !== turn) return;
    img.src = a.image;
    const now = JSON.stringify(a.parts); if (now !== was) { was = now; parts(a.parts); }
    if (a.next !== null && !ctx.preview) timer = setTimeout(show, Math.min(Math.max(a.next - Date.now(), 1000), LONGEST));
  }
  /** It did not work this time: the clock on a card must not stand still for good. */
  const later = (my) => { if (!gone && my === turn && !ctx.preview) timer = setTimeout(show, AGAIN); };
  /** Several reasons at once are one drawing. */
  const soon = () => { if (waits || gone) return; waits = true; queueMicrotask(() => { waits = false; show(); }); };
  function parts(all) {
    const back = over.contains(document.activeElement) ? [...over.children].indexOf(document.activeElement) : -1;
    over.replaceChildren(...all.map((p) => {
      const style = p.r.map((v, i) => `${["left", "top", "width", "height"][i]}:${v}px`).join(";");
      return p.button ? el("button", { type: "button", style, "aria-label": p.text, onclick: () => tap(p) }) : el("span", { style }, p.text);
    }));
    if (back >= 0) over.children[back]?.focus({ preventScroll: true });
    ctx.node.dispatchEvent(new Event("parts"));   // whoever leads the keyboard through the cards looks again
  }
  async function tap({ r: [x, y, w, h], look }) { let what; await ctx.act("That did not work. Try again.", "widget_tap", { id: ctx.id, x: x + w / 2, y: y + h / 2, look: look ?? null }, (v) => { what = v; }); if (what === "options") ctx.options?.(); }

  const eye = new MutationObserver(() => { const m = ctx.node.classList.contains("mono"); if (m !== mono) { mono = m; soon(); } });
  if (!ctx.preview) { hear(); live.add(soon); eye.observe(ctx.node, { attributes: true, attributeFilter: ["class"] }); }
  ctx.on("settings", soon); ctx.on("seen", (yes) => yes && soon()); if (weather) ctx.on("weather", soon);
  if (song) ctx.on("status", (s) => { const m = s?.media, k = JSON.stringify(m ? [m.title, m.artist, m.playing, m.position_s, m.duration_s, m.art?.length] : 0); if (k !== heard) { heard = k; soon(); } });
  soon();
  return {
    node: [img, over],
    /** Another choice or one glass more: the old picture and its buttons stay until the new ones are there. */
    keep(i) { if (i.size !== ctx.size) return false; ctx.opt = { ...start, ...i.opt }; soon(); return true; },
    stop() { gone = true; clearTimeout(timer); live.delete(soon); eye.disconnect(); },
  };
}

// ---------- the kinds ----------
const every = (key, label, choices) => ({ key, label, type: "choice", choices });
export const record = drawn("record", "Record Player", "The song that is playing, as a record with its cover.", ["s", "m"], { start: { colour: "rose" }, song: true, options: [colour] });
export const moon = drawn("moon", "Moon", "The moon as it stands tonight, and when it is full.", ["s", "m"], { options: [every("colour", "Color", [["sky", "Night Sky"], ["plain", "Like the Other Widgets"]])] });
export const daylight = drawn("daylight", "Daylight", "The way of the sun today, from sunrise to sunset.", ["s", "m"], { weather: true });
export const flip = drawn("flip", "Flip Clock", "The time on falling leaves.", ["s", "m"], { start: { colour: "plain" }, options: [colour] });
export const year = drawn("year", "Year", "A dot for each day of the year, and how many are left.", ["s", "m", "l"], { start: { colour: "sage" }, options: [colour, every("count", "Show", [["left", "Days Left"], ["gone", "Days Gone"], ["percent", "Percent"]])] });
export const instant = drawn("instant", "Instant Photo", "One of your pictures as an instant photo, with your own words.", ["s", "l"], {
  start: { colour: "paper" },
  options: [{ key: "folder", label: "Folder", type: "folder" }, { key: "text", label: "Words", type: "text" }, every("every", "New Picture", [["hour", "Every Hour"], ["day", "Every Day"]]), colour] });
export const words = drawn("words", "Words", "A few good words for each day, or your own.", ["s", "m", "l"], {
  start: { colour: "lilac" },
  options: [{ key: "text", label: "Your Words", type: "text", hint: "Leave it empty for new words each day." }, every("style", "Letters", [["serif", "Book"], ["italic", "Slanted"], ["hand", "Handwriting"]]), colour] });
export const date = drawn("date", "Date", "Today, large and quiet, with the week.", ["s", "m"], { start: { colour: "paper" }, options: [colour] });
export const water = drawn("water", "Water", "The glasses you drank today. Click to add one.", ["s"], { start: { colour: "sky" }, options: [every("goal", "Goal", [6, 8, 10, 12].map((n) => [n, `${n} Glasses`])), colour] });

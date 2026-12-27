// Notes: a sheet of paper to write on. The field is never built anew while it lives: whatever comes from the store, the newest typed text wins.
import { el, ic, setText } from "../kit.js";

const REST = 600, LONGEST = 4000, START = { colour: "yellow", large: false, text: "" };
const SAMPLE = "Buy milk and bread\nCall Sam about Friday\n\nIdeas for the garden:\nherbs by the door,\na bench in the sun";

function make(ctx) {
  const field = el("textarea", { class: "n-text", maxlength: LONGEST, spellcheck: "false", autocomplete: "off", placeholder: "Type a note…", "aria-label": "Note", dir: "auto", readonly: ctx.preview });
  const bad = el("p", { class: "n-bad", role: "status" }), node = el("div", { class: "n-paper" }, field, bad);
  let last, timer = 0, busy = false, next = false, failed = false, odd = null, again = null, past = [], dead = false;   // last: the text the store has, or was asked to keep

  function look(opt) { node.dataset.colour = opt.colour; node.toggleAttribute("data-large", !!opt.large); }
  function fill(text) { const a = field.selectionStart, b = field.selectionEnd; field.value = text; last = field.value; past = []; field.setSelectionRange(a, b); }
  function soon() { clearTimeout(timer); timer = setTimeout(save, REST); }
  function save(now) {
    clearTimeout(timer); timer = 0; if (field.value === last && !failed) return;
    if (busy && !dead && now !== true) { next = true; return; }   // one at a time, so that an older text never lands on a newer one
    past = [...past, last].slice(-20); last = field.value; busy = true; odd = null;
    let answer; try { answer = Promise.resolve(ctx.save({ text: last })); } catch (e) { answer = Promise.reject(e); }
    answer.then((r) => done(r !== false), () => done(false));
  }
  function done(ok) {
    busy = false; if (dead) return; failed = !ok;
    if (ok) bad.replaceChildren(); else if (!bad.firstChild) { bad.append(ic("warn"), "Not saved yet"); bad.title = "It is tried again in a few seconds."; }
    if (failed && !next && !timer) timer = setTimeout(save, 10000);
    if (next) { next = false; save(); } else if (ok && odd !== null) settle(odd);
  }
  /** The store has another text than the field. */
  function settle(text) {
    if (busy) { odd = text; return; }
    if (timer || next || failed) return;
    // A change of the colour that was on its way together with our text brings the older one back: say ours again, once.
    if (past.includes(text) && again !== field.value) { again = field.value; last = text; soon(); }
    else if (document.activeElement !== field) fill(text);
  }

  look(ctx.opt); fill(ctx.preview ? SAMPLE : String(ctx.opt.text ?? ""));
  if (ctx.preview) return { node };
  const leave = () => save(true);   // the page goes: nobody would send what waits
  const hide = () => { if (document.visibilityState === "hidden") save(); };
  field.addEventListener("input", soon); field.addEventListener("blur", save);
  // The page around us chooses, opens and deletes files with these keys.
  field.addEventListener("keydown", (e) => { if (e.key === "Tab") return; e.stopPropagation(); if (e.key === "Escape" && !e.isComposing) { e.preventDefault(); field.blur(); } });
  addEventListener("pagehide", leave); document.addEventListener("visibilitychange", hide);
  return {
    node,
    keep(item) {
      const opt = { ...START, ...item.opt }, text = String(opt.text ?? "").replace(/\r\n?/g, "\n"); ctx.node.dataset.size = item.size; look(opt);
      if (text !== field.value) settle(text); else odd = null;
      return true;
    },
    stop() { dead = true; save(); removeEventListener("pagehide", leave); document.removeEventListener("visibilitychange", hide); },
  };
}

export const notes = {
  kind: "notes", name: "Notes", says: "A note that stays in view.", sizes: ["s", "m", "l"], start: START, make,
  options: [
    { key: "colour", label: "Colour", type: "choice", choices: ["Yellow", "Blue", "Green", "Pink", "Purple", "Grey"].map((c) => [c.toLowerCase(), c]) },
    { key: "large", label: "Large Text", type: "flag" },
  ],
};

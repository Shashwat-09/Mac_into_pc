// The Mac: free pieces of glass on a grid of 64 with gaps of 12, in the order of the person. One of them can open a sheet with more in
// their place (details.js), and they can be arranged anew (edit.js).
import { el } from "../parts.js";
import { chosen, kept, PIECES, place } from "./pieces.js";
import { details } from "./details.js";
import { arrange } from "./edit.js";

const PITCH = 76, GLIDE_MS = 220, EASE = "cubic-bezier(.2, .8, .2, 1)";
export const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

export default function mac(ctx, d) {
  let list = chosen(ctx.settings?.controls), inside = null, editing = null, hadAll = "";
  const cells = new Map(), sheets = new Map();
  const bank = el("div", { class: "bank" }), start = el("button", { class: "cell edit-controls", onclick: () => edit() }, "Edit Controls");
  const node = el("div", { class: "mac" }, bank, start);
  const pieces = { ...d, open };
  const here = (names) => names.filter((n) => d.has(PIECES[n].needs));

  /** The plate of one piece. It stays the same element, so that focus, values and glass survive every change of the order. */
  function cell(name) {
    if (!cells.has(name)) {
      const c = el("div", { class: `cell spot ${PIECES[name].size}`, "data-name": name }, PIECES[name].make(pieces));
      cells.set(name, c);
    }
    return cells.get(name);
  }
  let following = 0;
  /** The glass goes along while plates are on their way. */
  function follow(ms) {
    const end = performance.now() + ms + 40; cancelAnimationFrame(following);
    const step = () => { ctx.move(); if (performance.now() < end) following = requestAnimationFrame(step); };
    step();
  }
  /** Puts these pieces in this order. slots: with round places for more below. glide: those that move glide there. order: the keys follow
   *  the order as well (not while one is in the hand: a moved element loses its pointer). */
  function lay(names, { slots = false, glide = false, order = true } = {}) {
    const before = glide && !still() ? new Map([...cells.values()].filter((c) => c.isConnected).map((c) => [c, c.getBoundingClientRect()])) : null;
    const all = here(names), { spots, free } = place(all, slots ? 2 : 0), had = document.activeElement;
    for (const c of [...bank.children]) if (!spots.has(c.dataset.name)) c.remove();
    all.forEach((n, i) => {
      const c = cell(n), { x, y, w, h } = spots.get(n), at = `${y + 1} / ${x + 1} / span ${h} / span ${w}`;
      if (c.style.gridArea !== at) c.style.gridArea = at;
      if (order ? bank.children[i] !== c : !c.isConnected) bank.insertBefore(c, order ? bank.children[i] ?? null : null);
    });
    for (const { x, y } of free) { const s = el("i", { class: "slot" }); s.style.gridArea = `${y + 1} / ${x + 1}`; bank.append(s); }
    if (bank.contains(had) && document.activeElement !== had) had.focus({ preventScroll: true });
    if (before) {
      for (const n of all) {
        const c = cell(n), a = before.get(c), b = c.getBoundingClientRect();
        if (!a) c.animate({ opacity: [0, 1], transform: ["scale(.8)", "none"] }, { duration: GLIDE_MS, easing: EASE });
        else if (Math.abs(a.left - b.left) + Math.abs(a.top - b.top) > 1) c.animate({ transform: [`translate(${a.left - b.left}px, ${a.top - b.top}px)`, "none"] }, { duration: GLIDE_MS, easing: EASE });
      }
      follow(GLIDE_MS);
    }
    ctx.draw();
    return spots;
  }

  // ---------- a sheet with more, in place of the pieces ----------
  let from = null;
  function open(what) {
    if (editing) return;
    if (what === "sound") return ctx.go("sound");
    from = document.activeElement; inside = what;
    if (!sheets.has(what)) sheets.set(what, details[what](pieces, back));
    node.replaceChildren(sheets.get(what)); sheets.get(what).opened?.(); ctx.draw();
    node.querySelector("button")?.focus({ focusVisible: false });
  }
  function back() {
    if (!inside) return false;
    inside = null; node.replaceChildren(bank, start); ctx.draw();
    from?.focus?.({ focusVisible: false });
    return true;
  }

  // ---------- another order ----------
  function edit() {
    editing = arrange(ctx, { bank, cell, lay, here, place, has: d.has, charge: d.charge, get list() { return list; }, set list(v) { list = v; }, kept, PITCH, theme: d.theme, end() {
      editing = null; node.append(start); lay(list); start.focus({ focusVisible: false });
    } });
    start.remove();
  }

  lay(list);
  return {
    node,
    update() { const all = here(list).join(); if (all !== hadAll) { hadAll = all; if (!editing) lay(list); } },
    settings(s) { editing?.theme(); const next = chosen(s.controls); if (!editing && next.join() !== list.join()) { list = next; lay(list); } },
    keys: (e) => {
      if (editing) return editing.keys(e);
      if (inside && (e.key === "Escape" || e.key === "Backspace")) return back();
      return false;
    },
    outside: (e) => editing ? editing.outside(e) : back(),
    stop: () => { cancelAnimationFrame(following); editing?.stop(); for (const s of sheets.values()) s.closed?.(); },
  };
}

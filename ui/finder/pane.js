// What the chosen files are: picture, name, facts, tags and what can be done with them. It stands at the right of the gallery and of
// "Show Preview", and is the last column of the columns.
import { div, span, image, showsItself } from "./views.js";
import { el, dot, sign } from "./menu.js";
import { dateWords, sizeWords, parentOf } from "./select.js";

const line = (cls, text) => { const d = div(cls); d.textContent = text; d.dir = "auto"; return d; };
const button = (cls, name, run) => { const b = el("button", cls); b.type = "button"; b.setAttribute("aria-label", name); b.addEventListener("click", () => run(b)); return b; };

/** A picture that stands until the next one has come, so that nothing blinks. */
export function stage(c) {
  const box = div("v-stage"); let turn = 0, imgs = [], soon = 0, late = 0;
  const clear = (keep) => { for (const i of imgs) if (i !== keep) { c.large.drop(i); i.parentNode.remove(); } imgs = keep ? [keep] : []; };
  const stop = () => { turn++; clearTimeout(soon); clearTimeout(late); };
  return {
    box,
    show(e, px) {
      stop(); if (!e) return clear();
      const t = turn;
      soon = setTimeout(() => {
        const img = image(), frame = div("v-pic wait", img), ready = () => { if (t === turn) { clear(img); frame.classList.remove("wait"); } };
        imgs.push(img); box.append(frame); c.tint(img, e); c.picture(img, e, px, { ok: ready, from: c.large }); late = setTimeout(ready, 250);
      }, imgs.length ? 60 : 0);
    },
    stop() { stop(); clear(); },
  };
}

let more = false;   // "Show More", for as long as the window lives
const known = new Map();   // path and date -> what file_info said
/** big: the picture above, else a small one beside the name (the gallery has it large already). */
export function pane(c, { cls = "v-side", big = true } = {}) {
  const pic = big ? stage(c) : null, small = big ? null : image(), words = div("v-words"), top = big ? words : div("v-who", div("v-pic", small), words), facts = div("v-facts"), acts = div("v-acts");
  const box = div(cls + (big ? " big" : ""), div("v-about", ...(pic ? [pic.box] : []), top, facts), acts);
  let list = [], shown = "", seen = "", turn = 0, timer = 0;
  let dates = [];   // [where it is written, the time]
  /** All dates in one form: the longest in which each of them stays on one line. */
  const write = () => { for (const how of box.clientWidth > 380 ? ["day", true, false] : [true, false]) { for (const [d, t] of dates) d.textContent = dateWords(t, c.now(), c.opts.h24, how); if (dates.every(([d]) => d.offsetHeight < 20)) return; } };
  const common = () => list.length ? c.tags(list[0]).filter((t) => list.every((e) => c.tags(e).includes(t))) : [];
  const keyOf = (e) => e.path + "|" + e.modified;
  /** Only files are asked for by themselves: the size of a folder is counted, and a file in the cloud would be fetched. */
  function ask(e) {
    const k = keyOf(e), my = ++turn; clearTimeout(timer);
    if (!c.api.info || known.has(k) || !(more || !e.is_dir && !e.online_only) || /^(mac_into_pc|shell):/.test(e.path)) return;
    timer = setTimeout(() => Promise.resolve(c.api.info(e.path)).then((i) => { if (known.size > 300) known.clear(); known.set(k, i); if (my === turn) draw(); }, () => {}), 120);
  }
  function draw() {
    const e = list[0], several = list.length > 1, i = e && !several ? known.get(keyOf(e)) : null, dl = el("dl"), parts = [];
    const row = (k, v) => { if (v) dl.append(div("v-fact", el("dt", "", k), el("dd", "", v))); }, date = (k, t) => { const d = el("dd"); dates.push([d, t]); dl.append(div("v-fact", el("dt", "", k), d)); };
    dates = [];
    if (!e) { words.replaceChildren(); facts.replaceChildren(); acts.replaceChildren(); return; }
    const files = list.filter((x) => !x.is_dir);
    words.replaceChildren(...(several ? [line("v-title", `${list.length.toLocaleString("en")} items`), line("v-sub", files.length ? sizeWords(files.reduce((n, x) => n + (x.size ?? 0), 0)) : "Folders")]
      : [line("v-title", c.name(e)), line("v-sub", e.is_dir || e.size == null ? e.type_name : `${e.type_name} - ${sizeWords(e.size)}`)]));
    if (!several && e.modified) {
      const b = button("v-link", more ? "Show less information" : "Show more information", () => { more = !more; ask(e); draw(); facts.querySelector(".v-link")?.focus({ preventScroll: true }); }); b.append(more ? "Show Less" : "Show More");
      parts.push(div("v-infohead", span("", "Information"), b));
      date("Created", e.created); date("Modified", e.modified);
      if (more && i?.opened) date("Last opened", i.opened);
      if (i?.width && i.height) row("Dimensions", `${i.width}\u00d7${i.height}`);
      if (more) {
        if (i?.is_dir) row("Contains", `${(i.files + i.folders).toLocaleString("en")} items, ${sizeWords(i.size)}${i.partly ? " or more" : ""}`);
        row("Where", e.where ?? parentOf(e.path).split("\\").filter(Boolean).join(" \u203a "));
      }
      if (e.online_only) row("Status", "Only in the cloud");
      parts.push(dl);
    }
    if (c.api.canTag?.(list)) {
      const has = common(), b = button("v-tags", has.length ? `Tags: ${has.join(", ")}` : "Add tags", (b) => c.api.tagMenu(list, b));
      b.append(...(has.length ? has.map((t) => span("v-tag", dot(t), t)) : [span("v-hint", "Add Tags\u2026")])); parts.push(div("v-infohead", "Tags"), b);
    }
    facts.replaceChildren(...parts); write();
    const act = (name, s, run) => { const b = button("v-act", name, run); b.append(sign(s), span("", name)); return b; };
    acts.replaceChildren(...(c.api.canMark?.(list) ? [act("Markup", "pen", () => c.api.mark(e))] : []), act("More\u2026", "dots", (b) => c.api.more(list, b)));
  }
  const eye = new ResizeObserver(write); eye.observe(box);
  return {
    el: box,
    show(next, force) {
      list = next; const e = list[0], k = JSON.stringify([list.length > 1 ? [list.length, list.reduce((n, x) => n + (x.size ?? 0), 0)] : e && [e, c.name(e)], common(), c.opts.h24]);
      if (k === shown && !force) return; shown = k;
      const p = e ? keyOf(e) + (e.is_dir ? c.tags(e)[0] : "") : "";
      if (p !== seen) {
        seen = p;
        if (big) pic.show(e, e && showsItself(e) ? 512 : 256);
        else if (e) { c.tint(small, e); c.picture(small, e, 46); } else c.pics.drop(small);
      }
      if (e && list.length === 1) ask(e); else turn++;
      draw();
    },
    stop() { eye.disconnect(); turn++; clearTimeout(timer); pic?.stop(); if (small) c.pics.drop(small); box.remove(); },
  };
}

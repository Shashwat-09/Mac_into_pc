// Photos: a picture of a folder that changes softly now and then.
import { data, el, ic, quiet, setText, KEEP } from "../kit.js";
import { call, thumbUrl } from "../../bridge.js";

// NONE stops a picture that still loads. An empty address would too, but then decode() never answers and keeps the whole card.
const FADE = 260, TRIES = 60, AGAIN = 5 * 60_000, NONE = "data:,";
/** Puts a layer over the present one, softly where that can be seen, and takes the old one away. Never more than two and the new one. */
export function lay(box, layer) {
  const old = [...box.children]; for (const o of old.splice(0, Math.max(0, old.length - 2))) o.remove();
  box.append(layer); const clear = () => { for (const o of old) o.remove(); };
  if (!old.length) return;
  if (!data.seen || document.hidden || matchMedia("(prefers-reduced-motion: reduce)").matches) return clear();
  layer.animate({ opacity: [0, 1] }, { duration: FADE, easing: "ease-out" }).onfinish = clear;
}
/** At the end of a widget: no fade runs on, nothing is touched later. */
export const calm = (box) => { for (const a of box.getAnimations({ subtree: true })) { a.onfinish = null; a.cancel(); } };
/** A number for a word, the same one tomorrow. */
export const hash = (s) => { let h = 0x811c9dc5; for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193); h ^= h >>> 15; h = Math.imul(h, 0x2c1b3c6d); return (h ^ h >>> 13) >>> 0; };
export const drawing = (w, h, inside) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${inside}</svg>`);

const HILLS = () => drawing(600, 480, `<defs><linearGradient id="s" x2="0" y2="1"><stop stop-color="#3b5f96"/><stop offset=".45" stop-color="#d99a8b"/><stop offset=".62" stop-color="#ffd9a0"/></linearGradient><linearGradient id="l" x2="0" y2="1"><stop stop-color="#e9b48f"/><stop offset="1" stop-color="#34507a"/></linearGradient></defs>
<path fill="url(#s)" d="M0 0h600v480H0z"/><circle cx="404" cy="236" r="30" fill="#fff3d6"/><circle cx="404" cy="236" r="62" fill="#fff3d6" opacity=".22"/>
<path fill="#8d7f9f" d="M0 262l78-54 52 30 86-92 70 74 44-26 92 76 64-40 114 62v60H0z"/><path fill="#fff" opacity=".6" d="M216 146l-30 32 18-4 12 12 14-14 14 6z"/><path fill="#5d6690" d="M0 300l96-44 88 34 110-52 98 50 92-28 116 44v40H0z"/>
<path fill="url(#l)" d="M0 330h600v150H0z"/><path stroke="#fff3d6" stroke-width="4" stroke-linecap="round" opacity=".7" d="M380 346h48M388 362h34M370 380h60M392 398h26"/>
<path fill="#24395a" d="M0 330c70-22 130-14 190 2 40 10 80 6 110 0H0zM600 480H250c70-34 120-74 210-88 50-8 100-6 140-14z"/><path fill="#1b2c48" d="M486 400l16-60 16 60zM512 404l20-82 20 82zM548 400l15-56 15 56zM40 334l12-46 12 46zM60 336l15-60 15 60z"/>`);

// Which picture each widget of this page has, so that two of them differ.
const taken = new Map(), asking = new Map();
const listOf = (folder) => asking.get(folder) ?? asking.set(folder, quiet("widget_photos", { folder }).finally(() => asking.delete(folder))).get(folder);
const dayOf = (d) => `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
const TURNS = { "5m": (d) => Math.floor((d.getHours() * 60 + d.getMinutes()) / 5), hour: (d) => d.getHours(), day: () => 0 };
const nameOf = (path) => path.split(/[\\/]/).pop();

export const photos = {
  kind: "photos", name: "Photos", says: "Pictures from a folder, a new one now and then.", sizes: ["s", "m", "l"],
  options: [{ key: "folder", label: "Folder", type: "folder" }, { key: "every", label: "New Picture", type: "choice", choices: [["5m", "Every 5 Minutes"], ["hour", "Every Hour"], ["day", "Every Day"]] }], start: { folder: null, every: "hour" },
  make(ctx) {
    const me = {}, bad = new Set(), turnOf = TURNS[ctx.opt.every] ?? TURNS.hour, picture = (src) => el("img", { src, alt: "", draggable: "false" });
    let over = false, order = null, day = "", turn = "", tried = 0, now = null, asked = 0, load = 0, loading = null;
    const view = el("button", { class: "wl-photo", onclick: () => now && ctx.act("This picture could not be opened.", "quicklook", { path: now }) });
    const words = el("b"), choose = el("button", { class: "wl-choose", onclick: async () => {
      let path; try { path = await call("pick_file", { kind: "folder" }); } catch { if (!over) setText(words, "That window did not open. Try again."); return; }
      if (!path || over) return; ctx.save({ folder: path }); if (path === ctx.opt.folder) ask(new Date());   // the same one again: look what is in it now
    } }, "Choose a Folder\u2026"), none = el("div", { class: "wl-none" }, ic("image"), words, choose);
    /** text: why there is no picture; "" while that is not known yet; null: there is one. */
    const empty = (text) => { none.hidden = text === null; view.hidden = !none.hidden; if (none.hidden) return; setText(words, text); words.hidden = choose.hidden = !text; now = null; calm(view); view.replaceChildren(); };
    if (ctx.preview) { empty(null); view.append(picture(HILLS())); return { node: view }; }
    empty("");

    async function next(from) {
      const my = ++load; if (loading) loading.src = NONE; loading = null;
      if (!order.length) return empty("No Pictures");
      const others = new Set([...taken].filter(([k]) => k !== me).map(([, p]) => p)), round = order.map((_, i) => order[(from + i) % order.length]).filter((p) => !bad.has(p));
      const fresh = round.filter((p) => p !== now && !others.has(p)); if (!fresh.length && now && order.includes(now)) return;
      let misses = 0;
      for (const path of fresh.length ? fresh : round) {
        taken.set(me, path); const img = loading = picture(thumbUrl(path, ctx.size === "s" ? 512 : 1024));
        const ok = await img.decode().then(() => true, () => false); if (over || my !== load) return;
        loading = null;
        if (ok) { now = path; empty(null); lay(view, img); view.setAttribute("aria-label", `Open ${nameOf(path)} in Quick Look`); view.title = nameOf(path); return; }
        bad.add(path); if (++misses === TRIES) { turn = ""; break; }   // the next ones in a minute
      }
      if (!misses || bad.size >= order.length) bad.clear();
      taken.delete(me); empty("These pictures cannot be shown.");
    }
    async function ask(d) {
      asked = +d; const mine = ++tried, today = dayOf(d), a = await listOf(ctx.opt.folder || null); if (over || mine !== tried) return;
      if (a === KEEP || !Array.isArray(a?.paths)) { if (!order) empty("The folder cannot be read."); return; }
      day = today; bad.clear();
      // Mixed by the day and the widget: the same after a restart, another one tomorrow and in the next widget.
      order = a.paths.map((p) => [hash(`${day}|${ctx.id}|${p}`), p]).sort((x, z) => x[0] - z[0]).map((x) => x[1]);
      turn = ""; tick(new Date());
    }
    function tick(d) {
      if ((dayOf(d) !== day || !order?.length) && (d - asked >= AGAIN || d < asked)) return void ask(d);
      if (!order) return;
      const t = `${dayOf(d)} ${turnOf(d)}`; if (t === turn) return; turn = t; next(turnOf(d));
    }
    ctx.every("minute", tick);
    return { node: [view, none], stop() { over = true; load++; if (loading) loading.src = NONE; loading = null; taken.delete(me); calm(view); } };
  },
};

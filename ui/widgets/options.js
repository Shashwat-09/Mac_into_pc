// The options of one widget: a small sheet beside its card, one row for each option its face names. Every change is saved at once, so
// the card shows it. Kinds of options: city, cities (four of them), picks
// (several of something the face looks up), choice, folder, flag, text (`hide`: as dots).
import { call } from "../bridge.js";
import { kinds, el, ic } from "./kit.js";
import { openMenu, closeMenu, menuOpen, page } from "../finder/menu.js";

const link = el("link", { rel: "stylesheet", href: new URL("options.css", import.meta.url).href }); let dressed = false;
const dressing = new Promise((r) => { link.onload = link.onerror = () => { dressed = true; r(); }; }); document.head.append(link);

const EDGE = 8, AWAY = 14, TYPING = 250, CITIES = 4, HERE = "This PC";
const why = (e, sentence) => typeof e === "string" && e.trim() && e.length < 91 ? e : sentence;
let count = 0, now = null;

/** anchor: the card. item: as the store has it. save(patch) for its `opt` may say no with a sentence, or with false when it has said it itself: the
 *  row goes back then. closed() once at the end. Gives { close }. */
export function openOptions(anchor, item, { save, closed } = {}) {
  now?.close();
  const face = kinds.get(item.kind), opt = { ...face?.start, ...item.opt }, stop = new AbortController(), { signal } = stop, back = document.activeElement, calm = matchMedia("(prefers-reduced-motion: reduce)").matches, last = [], kept = { ...opt };
  let over = false, drag = null;   // drag: ends the move of a row and puts it back
  const oops = el("p", { class: "oops", role: "alert", hidden: true }), say = (s) => { oops.textContent = s; oops.hidden = !s; };
  const name = face?.name ?? "Widget", bye = el("button", { class: "btn main", type: "button", onclick: () => close() }, "Done"), rows = el("div", { class: "w-opts-rows scroll" });
  const sheet = el("section", { class: "w-opts", role: "dialog", "aria-label": `Options of ${name}`, tabindex: "-1" }, el("h2", { class: "cut" }, name), rows, oops, el("div", { class: "w-opts-foot" }, bye));

  /** Saves one value. When that does not work, undo() puts the row back, unless something newer stands in it by then.
   *  more: other values that have to change with it; their rows are drawn anew. */
  const again = [];
  async function set(key, value, undo, more = {}) {
    const all = { [key]: value, ...more }, rest = Object.keys(more), others = () => { if (rest.length) for (const f of again) f(); };
    Object.assign(opt, all); say(""); others();
    try { if (await save?.(all) !== false) { Object.assign(kept, all); return true; } } catch (e) { say(why(e, "This could not be saved.")); }
    for (const k of rest) if (opt[k] === all[k]) opt[k] = kept[k];
    others(); if (opt[key] === value) { opt[key] = kept[key]; undo?.(); } return false;
  }
  function row(o) {
    const id = `w-opt-${++count}`, label = el("label", { for: id, id: id + "l" }, o.label), make = { city, cities, picks, choice, folder, flag, text }[o.type]; if (!make) return "";
    const made = make(o, id); if (o.type === "cities" || o.type === "picks") return made; return el("div", { class: `w-opt w-opt-${o.type}` }, label, made);
  }

  // ---------- one of a few, yes or no, words ----------
  function choice(o, id) {
    const all = o.choices ?? [], words = el("span", { class: "cut" }), draw = () => { words.textContent = all.find(([v]) => v === opt[o.key])?.[1] ?? all[0]?.[1] ?? ""; }; draw();
    return el("button", { class: "w-pick", type: "button", id, "aria-haspopup": "menu", "aria-expanded": "false", "aria-labelledby": `${id}l ${id}`,
      onclick: (e) => openMenu(all.map(([v, text]) => ({ label: text, on: v === (opt[o.key] ?? all[0]?.[0]), run: () => { if (v !== opt[o.key]) { set(o.key, v, draw, o.also?.(v, opt)); draw(); } } })), e.currentTarget, o.label) }, words, ic("chevron"));
  }
  function flag(o, id) {
    const draw = () => b.setAttribute("aria-checked", !!opt[o.key]), b = el("button", { class: "switch", type: "button", role: "switch", id, onclick: () => { set(o.key, !opt[o.key], draw); draw(); } }); draw(); return b;
  }
  function text(o, id) {
    const f = el("input", { class: o.hide ? "field w-dots" : "field", type: "text", id, spellcheck: "false", autocomplete: "off", maxlength: "2000", dir: "auto", ...(o.hint ? { "aria-describedby": id + "h" } : {}) }), draw = () => { const v = opt[o.key]; f.value = shown = typeof v === "string" ? v : ""; }; let timer = 0, shown = ""; draw();
    // Not at each letter: the card is built anew each time. What is hidden may be an address, and half of one must not be asked for: it is saved when it is whole.
    const flush = () => { clearTimeout(timer); if (f.value !== shown) { shown = f.value; set(o.key, f.value, draw); } };   // untouched stays untouched, whatever is kept there
    f.addEventListener("input", (e) => { clearTimeout(timer); if (!e.isComposing && (!o.hide || e.inputType === "insertFromPaste")) timer = setTimeout(flush, TYPING); }); if (!o.hide) f.addEventListener("compositionend", flush); f.addEventListener("blur", flush); f.addEventListener("keydown", (e) => { if (e.key === "Enter") flush(); }); last.push(flush); if (!o.hint && !o.hide) return f;
    const eye = o.hide ? [el("button", { class: "w-eye", type: "button", "aria-label": `Show ${o.label}`, "aria-pressed": "false", title: "Show", onpointerdown: (e) => e.preventDefault(), onclick: () => { const on = f.classList.toggle("w-dots"); eye[0].setAttribute("aria-pressed", !on); } }, ic("eye"))] : [];
    return el("div", { class: "w-city" }, f, ...eye, ...(o.hint ? [hintOf(o, id)] : []));
  }
  const hintOf = (o, id) => el("p", { class: "w-note", id: id + "h" }, o.hint);
  function folder(o, id) {
    const none = o.none ?? "Pictures", path = el("span", { class: "cut" });   // o.none: the word for no folder of one's own
    const back = el("button", { class: "w-x", type: "button", "aria-label": `Back to ${none}`, title: `Back to ${none}`, onclick: () => { set(o.key, null, show); show(); b.focus({ preventScroll: true }); } }, ic("close"));
    const show = () => { const p = typeof opt[o.key] === "string" ? opt[o.key] : ""; path.replaceChildren(el("bdi", {}, p ? String(p).replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p : none)); path.title = p; back.hidden = !p; }; show();
    const b = el("button", { class: "btn", type: "button", id, "aria-labelledby": `${id}l ${id}`, onclick: async () => {
      b.disabled = true; say(""); let p = null; try { p = await call("pick_file", { kind: "folder" }); } catch (e) { say(why(e, "The folder could not be chosen.")); }
      b.disabled = false; if (!over && (document.activeElement === document.body || !document.activeElement)) b.focus({ preventScroll: true });
      if (typeof p === "string" && p && p !== opt[o.key]) { set(o.key, p, show); show(); }
    } }, "Choose\u2026"); return el("div", { class: "w-opt-side" }, path, back, b);
  }

  // ---------- cities, and other things that are looked up by name ----------
  const CITY = { empty: HERE, found: "Cities Found", none: "No city with that name was found.", broken: "Cities could not be looked up. Check the internet connection.",
    find: async (q) => ((await call("weather_find", { q })) ?? []).map((p) => ({ name: p.name, note: p.region, value: { name: p.name, zone: p.zone, lat: p.lat, lon: p.lon } })) };
  /** value: what is chosen, with a `name`, or null. picked(value) saves it and gives whether that worked. once: the field is only for finding and empties itself. */
  function field(id, label, value, picked, { find, empty, found: title, none, broken, once } = CITY) {
    const list = el("div", { class: "w-found", role: "listbox", id: id + "f", "aria-label": title, hidden: true }), note = el("p", { class: "w-note", role: "status", hidden: true });
    const f = el("input", { class: "field", type: "text", id, role: "combobox", "aria-autocomplete": "list", "aria-expanded": "false", "aria-controls": id + "f", placeholder: empty, spellcheck: "false", autocomplete: "off", maxlength: "80", dir: "auto", ...(label ? { "aria-label": label } : {}) });
    let turn = 0, timer = 0, hot = -1, found = [];
    const draw = () => { f.value = value?.name ?? ""; };
    const mark = (i) => { hot = i; [...list.children].forEach((r, k) => r.setAttribute("aria-selected", k === i)); const r = list.children[i]; r ? f.setAttribute("aria-activedescendant", r.id) : f.removeAttribute("aria-activedescendant"); r?.scrollIntoView({ block: "nearest" }); };
    const fill = (places, sentence = "") => {
      found = places; note.textContent = sentence; note.hidden = !sentence; list.hidden = !places.length; f.setAttribute("aria-expanded", !!places.length);
      list.replaceChildren(...places.map((p, i) => el("div", { class: "w-place", role: "option", id: `${id}f${i}`, onclick: () => choose(p) }, el("bdi", { class: "cut" }, p.name), el("bdi", { class: "cut cap" }, p.note ?? "")))); mark(places.length ? 0 : -1);
    };
    const hush = () => { turn++; clearTimeout(timer); fill([]); };
    const put = async (v) => { if (once) { draw(); return void picked(v); } const was = value; value = v; draw(); if (!await picked(v) && value === v) { value = was; draw(); } };
    const choose = (p) => { hush(); put(p.value); };
    async function ask() {
      clearTimeout(timer); const my = ++turn, q = f.value.trim(); if (!q && !once) return fill([]);   // some have things to offer before a word is typed
      let got = [], sentence = q ? none : ""; try { got = await find(q); if (!Array.isArray(got)) got = []; } catch (e) { sentence = why(e, broken); }
      if (my === turn && !over) fill(got, got.length ? "" : typeof sentence === "function" ? sentence() : sentence);   // an answer to older words comes too late
    }
    f.addEventListener("input", (e) => { clearTimeout(timer); if (!f.value.trim()) { hush(); if (value) put(null); if (once) ask(); return; } if (!e.isComposing) timer = setTimeout(ask, TYPING); });
    f.addEventListener("compositionend", () => { clearTimeout(timer); timer = setTimeout(ask, TYPING); });
    f.addEventListener("focus", () => f.select()); if (once) f.addEventListener("click", () => { if (!f.value && !found.length) ask(); });
    // Words without a choice mean nothing: the city that counts stands there again.
    f.addEventListener("blur", () => { hush(); draw(); });
    list.addEventListener("pointerdown", (e) => e.preventDefault());   // the field keeps the focus, or its blur would take the list away before the click
    f.addEventListener("keydown", (e) => {
      const by = { ArrowDown: 1, ArrowUp: -1 }[e.key]; if (e.isComposing) return;
      if (by && found.length) mark((hot + by + found.length) % found.length); else if (once && by > 0 && !f.value) ask(); else if (e.key === "Enter") { if (found[hot]) choose(found[hot]); else if (f.value.trim() && f.value !== value?.name) ask(); } else if (e.key === "Escape" && (found.length || !note.hidden || f.value !== (value?.name ?? ""))) { hush(); draw(); } else return;
      e.preventDefault(); e.stopPropagation();
    });
    last.push(() => clearTimeout(timer)); draw(); return el("div", { class: "w-city" }, f, list, note);
  }
  function city(o, id) { return field(id, "", opt[o.key]?.name ? opt[o.key] : null, (v) => set(o.key, v)); }
  function cities(o) {
    // The face draws only what is named, so this PC is written as such.
    const now = Array.from({ length: CITIES }, (_, i) => { const c = Array.isArray(opt[o.key]) ? opt[o.key][i] : null; return c?.name && !c.here ? c : null; });
    return el("fieldset", { class: "w-opt-many" }, el("legend", {}, o.label), ...now.map((c, i) => field(`w-opt-${++count}`, `City ${i + 1} of ${CITIES}`, c, async (x) => {
      const was = now[i]; now[i] = x; const ok = await set(o.key, now.map((v) => v ?? { here: true })); if (!ok && now[i] === x) now[i] = was; return ok;
    })));
  }
  /** Chosen things in their order, o.count at most (a number, or by size), with a field that finds more by name: o.find(words) -> [{ name, note?, value }].
   *  Those that only a larger size shows stay in the list, unseen, and move up when there is room. While there are such, a new one takes the last
   *  place that is seen and the others go one further; one of the unseen can be found and taken up in the same way. */
  function picks(o) {
    const most = typeof o.count === "function" ? o.count(item.size) : o.count ?? 1, id = `w-opt-${++count}`, notes = new Map(), key = (v) => JSON.stringify(v), read = () => (Array.isArray(opt[o.key]) ? opt[o.key] : []).filter((v) => v?.name);
    // Removed and another one added: the unseen ones stay, as long as the largest size has room for them.
    const largest = typeof o.count === "function" ? Math.max(...["s", "m", "l"].map(o.count)) : most;
    let all = read(), twice = false;
    const list = el("div", { class: "w-chosen", role: "list", "aria-label": o.label }), full = el("p", { class: "w-note", role: "status" }), tip = el("p", { class: "sr", id: id + "t" }, "Alt with an arrow key moves it, Delete removes it."), hint = o.hint ? hintOf(o, id) : "";
    const seek = field(id, `Add to ${o.label}`, null, (v) => {
      const next = all.length < most ? [...all, v] : [...all.slice(0, most - 1), v, all[most - 1], ...all.slice(most).filter((x) => key(x) !== key(v))].slice(0, Math.max(all.length, largest));
      keep(next, next.length === most ? most - 1 : null);
    }, { once: true, empty: "Search to Add", found: "Found", broken: "This could not be looked up.",
      none: () => twice ? "This is in the list already." : "Nothing with that name was found.",
      find: async (q) => { const got = ((await o.find(q, opt)) ?? []).filter((p) => p?.value), left = got.filter((p) => !all.slice(0, most).some((v) => key(v) === key(p.value))); twice = got.length > left.length; for (const p of got) notes.set(key(p.value), p.note); return left; } });
    const rows = () => [...list.children], lead = (n) => { for (const r of rows()) for (const x of [r, r.lastChild]) x.tabIndex = r === n ? 0 : -1; };
    function draw(focus = null) {
      const seen = all.slice(0, most);
      list.replaceChildren(...seen.map((v, i) => el("div", { class: "w-one", role: "listitem", tabindex: "-1", "aria-label": `${v.name}, ${i + 1} of ${seen.length}`, "aria-describedby": id + "t" }, el("span", { class: "w-words" }, el("bdi", { class: "cut" }, v.name), el("bdi", { class: "cut cap" }, notes.get(key(v)) ?? v.note ?? "")),
        el("button", { class: "w-x", type: "button", tabindex: "-1", "aria-label": `Remove ${v.name}`, title: "Remove", onclick: () => drop(i) }, ic("close")))));
      list.hidden = !seen.length; seek.hidden = all.length === most; const more = all.length - most; full.textContent = more > 0 ? `${more} more in a larger size.` : seek.hidden ? most === 1 ? "Remove it to choose another." : `All ${most} are chosen. Remove one to add another.` : ""; full.hidden = !full.textContent; if (hint) hint.hidden = seek.hidden;
      lead(rows()[Math.max(0, focus ?? 0)]); if (focus != null) (rows()[Math.min(focus, seen.length - 1)] ?? seek.firstChild).focus({ preventScroll: true }), document.activeElement.scrollIntoView({ block: "nearest" });
    }
    function keep(next, focus = null) { all = next; draw(focus); return set(o.key, next, () => { all = read(); draw(list.contains(document.activeElement) ? 0 : null); }); }
    const drop = (i) => keep(all.filter((_, k) => k !== i), i), move = (i, j, focus = j) => { if (j < 0 || j >= rows().length || i === j) return; const next = [...all]; next.splice(j, 0, ...next.splice(i, 1)); keep(next, focus); };
    list.addEventListener("focusin", (e) => lead(e.target.closest(".w-one")));
    list.addEventListener("keydown", (e) => {
      const i = rows().indexOf(e.target.closest(".w-one")), by = { ArrowUp: -1, ArrowDown: 1 }[e.key]; if (i < 0 || e.ctrlKey || e.metaKey) return;
      if (by && e.altKey) move(i, i + by); else if (by) (rows()[i + by] ?? (by > 0 && !seek.hidden ? seek.firstChild : null))?.focus(); else if (e.key === "Delete" || e.key === "Backspace") { if (!e.repeat) drop(i); } else return;
      e.preventDefault(); e.stopPropagation();
    });
    // By the mouse: the row follows the pointer, the others make room.
    list.addEventListener("pointerdown", (e) => {
      const r = e.target.closest(".w-one"), from = rows().indexOf(r); if (from < 0 || e.button || drag || e.target.closest("button")) return;
      const s = new AbortController(), o2 = { signal: s.signal }, y0 = e.clientY, n = rows().length, high = n > 1 ? rows()[1].offsetTop - rows()[0].offsetTop : 0; let to = from, dy = 0;
      const end = () => { s.abort(); drag = null; list.classList.remove("moves"); for (const x of rows()) { x.classList.remove("held"); x.style.transform = ""; } };
      try { r.setPointerCapture(e.pointerId); } catch { /* not a pointer of this page */ }
      r.addEventListener("pointermove", (m) => {
        if (m.pointerId !== e.pointerId || !high) return; if (!drag) { if (Math.abs(m.clientY - y0) < 4) return; drag = end; list.classList.add("moves"); r.classList.add("held"); }
        dy = Math.max(-from * high, Math.min((n - 1 - from) * high, m.clientY - y0)); to = from + Math.round(dy / high); rows().forEach((x, i) => { x.style.transform = `translateY(${i === from ? dy : i > from && i <= to ? -high : i < from && i >= to ? high : 0}px)`; });
      }, o2);
      r.addEventListener("pointerup", () => { const on = !!drag; end(); if (!on) return; const rest = dy - (to - from) * high; move(from, to); if (!calm && rest) rows()[to].animate([{ transform: `translateY(${rest}px)` }, { transform: "none" }], { duration: 140, easing: "ease-out" }); }, o2);
      for (const t of ["pointercancel", "lostpointercapture"]) r.addEventListener(t, end, o2); addEventListener("blur", (b) => { if (b.target === window) end(); }, o2);
    });
    again.push(() => { all = read(); draw(list.contains(document.activeElement) ? 0 : null); });
    draw(); return el("fieldset", { class: "w-opt-many" }, el("legend", {}, o.label), list, seek, full, hint, tip);
  }

  // ---------- where it lies ----------
  /** Beside the card where there is room, never outside of the window. */
  function place() {
    const W = page.right(), H = page.low(); sheet.style.maxHeight = H - 2 * EDGE + "px";
    const r = anchor.isConnected ? anchor.getBoundingClientRect() : { left: W / 2, right: W / 2, top: H / 3, width: 0, height: 0 }, w = sheet.offsetWidth, h = sheet.offsetHeight;
    const room = (x) => x >= EDGE && x + w <= W - EDGE, x = [r.right + AWAY, r.left - AWAY - w].find(room); let y = r.top;
    if (x == null) { const below = r.top + r.height + AWAY; y = below + h <= H - EDGE ? below : r.top - AWAY - h; }
    sheet.style.left = Math.max(EDGE, Math.min(x ?? r.left, W - w - EDGE)) + "px"; sheet.style.top = Math.max(EDGE, Math.min(y, H - h - EDGE)) + "px";
    sheet.style.setProperty("--gx", -sheet.offsetLeft + "px"); sheet.style.setProperty("--gy", -sheet.offsetTop + "px");
  }
  const sized = new ResizeObserver(place);

  // ---------- keys, closing ----------
  const stops = () => [...sheet.querySelectorAll("button, input, [tabindex]")].filter((n) => n.tabIndex >= 0 && !n.disabled && n.checkVisibility());
  function keys(e) {
    if (menuOpen() || e.isComposing) return;
    if (drag) { e.preventDefault(); e.stopImmediatePropagation(); if (e.key === "Escape") drag(); return; }
    if (e.key === "Escape") { if (sheet.contains(e.target)) return; e.preventDefault(); e.stopImmediatePropagation(); return close(); }   // inside, a field may want it first
    if (e.key !== "Tab") return;
    const all = stops(), i = all.indexOf(document.activeElement); e.preventDefault(); e.stopImmediatePropagation(); all[i < 0 ? e.shiftKey ? all.length - 1 : 0 : (i + (e.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
  }
  sheet.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.preventDefault(); close(); } });
  // What happens in here is not for the desktop below.
  for (const type of ["pointerdown", "mousedown", "click", "dblclick", "keydown", "keyup", "contextmenu", "copy", "cut", "paste", "dragstart"]) sheet.addEventListener(type, (e) => { e.stopPropagation(); if (type === "contextmenu" || type === "dragstart") e.preventDefault(); });
  function close() {
    if (over) return; drag?.(); const held = sheet.contains(document.activeElement) || menuOpen(); if (menuOpen()) closeMenu(false);
    for (const f of last) f(); over = true; stop.abort(); sized.disconnect(); if (now === me) now = null; sheet.inert = true;
    if (held) back?.isConnected && back !== document.body ? back.focus({ preventScroll: true }) : document.activeElement?.blur();
    if (calm || !dressed) sheet.remove(); else { sheet.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 110, fill: "forwards" }); setTimeout(() => sheet.remove(), 110); }
    closed?.();
  }
  rows.append(...(face?.options ?? []).map(row)); const me = now = { close };
  function start() {
    if (over) return; sheet.style.visibility = ""; place(); sized.observe(sheet); (stops()[0] ?? sheet).focus({ preventScroll: true });
    sheet.animate(calm ? [{ opacity: 0 }, { opacity: 1 }] : [{ opacity: 0, transform: "scale(.96)" }, { opacity: 1, transform: "none" }], { duration: 140, easing: "cubic-bezier(.2, .8, .2, 1)" });
    addEventListener("pointerdown", (e) => { if (!sheet.contains(e.target) && !e.target.closest?.(".pop-menu")) close(); }, { signal, capture: true });
    addEventListener("keydown", keys, { signal, capture: true }); addEventListener("resize", place, { signal });
  }
  sheet.style.visibility = "hidden"; document.body.append(sheet); dressed ? start() : dressing.then(start);
  return me;
}

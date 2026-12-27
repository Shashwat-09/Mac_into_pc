// "Edit Controls": every piece gets a round minus and can be dragged to another place, and at the left the gallery has all of them.
// What is seen is kept at once in the setting `controls`; Done, Esc and a press beside it only end the editing.
import { el, ic, invoke, why } from "../parts.js";
import { live, wallUrl } from "../../bridge.js";
import { battery, glyph } from "../../icons.js";
import { drawn } from "./signs.js";
import { FIRST, KINDS, PIECES, sign, SUGGESTED } from "./pieces.js";

/** The gallery as on the Mac, and the least it may be; between it and the edges of the screen. EDGE and TOP: the place of the panel in windows_ui.rs. */
const WIDE = 735, HIGH = 741, LEAST = 330, SLIM = 560, SIDE = 245, EDGE = 14, TOP = 46, PANEL = 292, GAP = 31;
// The gallery: how far the wallpaper runs under it, how much white lies on it (mac.css, --veil), how light a plate with white words may be.
const SOFT = 9, VEIL = .56, PLATE = 148;
const FAR = 4, HOME_MS = 180;
const HINT = "Drag a control to its place, or click it to add it.";
const fold = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** How a piece looks in the gallery and in the hand: a still picture of it. */
function picture(name, charge) {
  const p = PIECES[name], icon = () => sign(p.icon, p.size === "one" ? 32 : 24), n = el("span", { class: `pic ${p.size}`, "aria-hidden": "true" });
  if (name === "battery") { n.classList.add("charge"); const s = ic("bolt"); s.textContent = glyph(battery(charge.percent, charge.charging)); n.append(s, el("b", { class: "num" }, charge.percent + "%")); }
  else if (p.size === "one") n.append(icon());
  else if (p.size === "wide") n.append(el("span", { class: "round" }, icon()), el("span", { class: "words" }, ...(p.label ?? [p.name]).map((t, i) => el(i ? "span" : "b", {}, t))));
  else if (p.size === "big" && name !== "now_playing") { n.classList.add("card"); n.append(sign(p.icon, 30), el("b", {}, p.name)); }
  else if (p.size === "big") n.append(el("span", { class: "cover" }, icon()), el("b", {}, p.name), el("span", { class: "keys" }, ic("prev"), ic("play"), ic("next")));
  else n.append(el("b", {}, p.name), el("span", { class: "bar" }, el("i")));
  return n;
}
const chip = (icon, color, cls = "") => { const c = el("span", { class: "chip " + cls }, drawn(icon) ? sign(icon, 20) : ic(icon)); if (color) c.style.setProperty("--c", color); return c; };

/** board: see mac.js. Returns { keys, outside, stop }. */
export function arrange(ctx, board) {
  const { bank } = board, stop = new AbortController(), { signal } = stop;
  let list = [...board.list], hand = null, ended = false, chosen = "all", query = "";
  const screenW = live ? screen.availWidth : innerWidth, room = Math.min(HIGH, ctx.room), w = Math.max(LEAST, Math.min(WIDE, screenW - PANEL - GAP - 2 * EDGE)), slim = w < SLIM;
  const columns = Math.max(4, Math.min(6, Math.floor((w - (slim ? 0 : SIDE) - 36 + 12) / 76)));

  // ---------- the pieces ----------
  const tip = el("p", { class: "sr", id: "edit-tip" }, "Alt with an arrow key moves it, Delete takes it away.");
  const minus = (name) => el("button", { class: "minus", tabindex: "-1", "aria-label": `Remove ${PIECES[name].name}`, onclick: () => remove(name) }, ic("minus"));
  function dress(name) {
    const c = board.cell(name);
    if (c.querySelector(".minus")) return;
    c.firstElementChild.inert = true; c.append(minus(name));
    for (const [k, v] of [["tabindex", "0"], ["role", "group"], ["aria-label", PIECES[name].name], ["aria-describedby", "edit-tip"]]) c.setAttribute(k, v);
  }
  function undress(name) {
    const c = board.cell(name);
    c.querySelector(".minus")?.remove(); c.firstElementChild.inert = false;
    for (const k of ["tabindex", "role", "aria-label", "aria-describedby"]) c.removeAttribute(k);
  }
  function show(names, how) { names.forEach(dress); board.lay(names, { slots: true, ...how }); mark(); }
  async function keep() {
    board.list = list; list.forEach(dress);
    const mine = JSON.stringify(list);
    try { await invoke("set_settings", { patch: { controls: board.kept(list) } }); }
    catch (e) { if (!ended && mine === JSON.stringify(list)) tell(why(e, "This order could not be kept."), true); }
  }
  function add(name, at = list.length) {
    if (list.includes(name)) { tell(`${PIECES[name].name} is already in Control Center.`); board.cell(name).animate({ transform: ["none", "scale(1.06)", "none"] }, 240); return; }
    list.splice(at, 0, name); show(list, { glide: true }); keep(); tell(`${PIECES[name].name} was added.`);
    board.cell(name).scrollIntoView({ block: "nearest" });
  }
  function remove(name) {
    if (board.here(list).length < 2) return tell("The last control stays.");
    const i = list.indexOf(name), had = board.cell(name).contains(document.activeElement);
    list.splice(i, 1); undress(name); show(list, { glide: true }); keep(); tell(`${PIECES[name].name} was removed.`);
    if (had) (bank.children[Math.min(i, board.here(list).length - 1)])?.focus();
  }
  function shift(name, by) {
    const i = list.indexOf(name), to = Math.max(0, Math.min(list.length - 1, i + by));
    if (to === i) return;
    list.splice(i, 1); list.splice(to, 0, name); show(list, { glide: true }); keep(); board.cell(name).focus();
    tell(`${PIECES[name].name}, place ${to + 1} of ${list.length}.`);
  }

  // ---------- the gallery ----------
  const field = el("input", { class: "field", type: "text", placeholder: "Search Controls", "aria-label": "Search Controls", spellcheck: "false", autocomplete: "off", maxlength: "60" });
  const offered = Object.keys(PIECES).filter((n) => board.has(PIECES[n].needs));
  const item = (name) => {
    const n = el("button", { class: `item ${PIECES[name].size}`, tabindex: "-1", "data-item": name }, picture(name, board.charge()), el("span", { class: "under" }, PIECES[name].name));
    n.addEventListener("click", () => { if (!hand?.fly && performance.now() > quietUntil) add(name); });
    n.addEventListener("pointerdown", (e) => press(e, name, n.firstChild));
    return n;
  };
  const sections = [["first", "Suggestions", SUGGESTED.filter((n) => offered.includes(n))], ...Object.entries(KINDS).map(([k, [name]]) => [k, name, offered.filter((n) => PIECES[n].kind === k)])]
    .filter(([, , names]) => names.length).map(([kind, name, names]) => { const s = el("section", { "data-kind": kind, "aria-label": name }, el("h2", {}, name), el("div", { class: "items" }, ...names.map(item))); return s; });
  const rows = [["all", "All Controls"], ...Object.entries(KINDS).filter(([k]) => sections.some((s) => s.dataset.kind === k)).map(([k, v]) => [k, v[0]])].map(([k, name]) => {
    const b = el("button", { class: "kind", role: "option", tabindex: "-1", "data-kind": k, onclick: () => { chosen = k; filter(); } }, k === "all" ? el("span", { class: "chip all", "aria-hidden": "true" }, el("i"), el("i"), el("i"), el("i")) : chip(KINDS[k][1], KINDS[k][2]), el("span", { class: "cut" }, name));
    return b;
  });
  const kinds = el("div", { class: "kinds scroll", role: "listbox", "aria-label": "Kinds of Controls", "aria-orientation": slim ? "horizontal" : "vertical" }, ...rows);
  const intro = el("section", { class: "intro" }, el("div", {}, el("h2", {}, "Make It Yours"), el("p", {}, "Put in what you use and take out what you do not. A control goes where you drop it, the others make room for it, and every change is kept at once. Press Done to finish.")), miniature());
  const none = el("p", { class: "none", role: "status" }), body = el("div", { class: "shelf scroll" }, intro, ...sections, none);
  const hint = el("p", { class: "hint", role: "status" }, HINT), reset = el("button", { class: "btn", onclick: () => { list.forEach(undress); list = [...FIRST]; show(list, { glide: true }); keep(); tell("This is the first order again."); done.focus(); } }, "Reset");
  const done = el("button", { class: "btn main", onclick: () => finish() }, "Done");
  const gallery = el("section", { class: "gallery" + (slim ? " slim" : ""), role: "dialog", "aria-label": "Edit Controls" },
    el("div", { class: "left" }, el("label", { class: "find" }, ic("search"), field), kinds), el("div", { class: "right-side" }, body, el("footer", {}, hint, reset, done)));
  gallery.style.setProperty("--columns", columns);

  /** A small drawing of a screen with this gallery. */
  function miniature() {
    const n = el("div", { class: "mini", "aria-hidden": "true" }, el("i", { class: "m-sheet" }), el("div", { class: "m-bank" }, ...["wide", "big", "wide", "wide", "one", "one", "one", "one", "wide", "long", "long"].map((s) => el("i", { class: s }))));
    return n;
  }
  const tell = (text, bad = false) => { hint.textContent = text; hint.classList.toggle("bad", bad); };
  const items = () => [...body.querySelectorAll(".item")].filter((n) => !n.closest("[hidden]")); // also before the gallery is in the page
  function mark() {
    for (const n of body.querySelectorAll(".item")) { const used = list.includes(n.dataset.item); n.classList.toggle("used", used); n.setAttribute("aria-label", PIECES[n.dataset.item].name + (used ? ", in Control Center" : "")); }
    reset.hidden = list.join() === FIRST.join();
  }
  function filter() {
    const q = fold(query).split(/\s+/).filter(Boolean);
    let any = 0;
    if (q.length) chosen = "all";
    for (const s of sections) {
      let some = 0;
      for (const n of s.querySelectorAll(".item")) { const p = PIECES[n.dataset.item], hit = q.every((t) => fold(`${p.name} ${p.more} ${KINDS[p.kind][0]}`).includes(t)); n.hidden = !hit; some += hit; }
      s.hidden = !some || (q.length || chosen !== "all" ? s.dataset.kind === "first" || chosen !== "all" && s.dataset.kind !== chosen : false);
      any += !s.hidden;
    }
    intro.hidden = !!q.length || chosen !== "all";
    none.textContent = any ? "" : `No control found for \u201c${query.trim()}\u201d.`; none.hidden = !!any;
    for (const r of rows) { const on = r.dataset.kind === chosen; r.setAttribute("aria-selected", String(on)); r.tabIndex = on ? 0 : -1; }
    body.scrollTop = 0;
    const seen = items(); for (const n of body.querySelectorAll(".item")) n.tabIndex = -1; if (seen[0]) seen[0].tabIndex = 0;
  }
  field.addEventListener("input", () => { query = field.value; filter(); });
  field.addEventListener("keydown", (e) => { if (e.key === "ArrowDown") { e.preventDefault(); items()[0]?.focus(); } });
  kinds.addEventListener("keydown", (e) => {
    const all = rows.filter((r) => !r.hidden), i = all.indexOf(document.activeElement), to = { ArrowDown: i + 1, ArrowRight: i + 1, ArrowUp: i - 1, ArrowLeft: i - 1, Home: 0, End: all.length - 1 }[e.key];
    if (to == null) return;
    e.preventDefault(); if (all[to]) { all[to].focus(); all[to].click(); all[to].scrollIntoView({ block: "nearest", inline: "nearest" }); }
  });
  // The nearest one on that side.
  body.addEventListener("keydown", (e) => {
    const a = document.activeElement, [dx, dy] = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key] ?? [0, 0];
    if (!a.matches(".item") || !dx && !dy) return;
    e.preventDefault();
    const mid = (n) => { const r = n.firstChild.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }, [ax, ay] = mid(a); let best = null, least = Infinity;
    for (const n of items()) { const [x, y] = mid(n), ahead = dx ? dx * (x - ax) : dy * (y - ay), off = Math.abs(dx ? y - ay : x - ax); if (n === a || ahead < 8 || dx && off > 60) continue; const far = ahead + off * 2; if (far < least) [least, best] = [far, n]; }
    if (best) { a.tabIndex = -1; best.tabIndex = 0; best.focus(); best.scrollIntoView({ block: "nearest" }); } else if (dy < 0) field.focus();
  });

  // ---------- by hand ----------
  let quietUntil = 0;
  function press(e, name, plate) {
    if (e.button || hand || e.target.closest(".minus")) return;
    const box = plate.getBoundingClientRect();
    hand = { name, plate, box, id: e.pointerId, x: e.clientX, y: e.clientY, before: [...list], fly: null, own: list.includes(name) };
  }
  bank.addEventListener("pointerdown", (e) => { const c = e.target.closest(".spot"); if (c) press(e, c.dataset.name, c); }, { signal });
  function begin() {
    const { name, box, own } = hand;
    if (!own && list.includes(name)) return;
    const fly = el("div", { class: "fly" }, picture(name, board.charge()));
    fly.style.width = box.width + "px"; fly.style.height = box.height + "px";
    document.body.append(fly); hand.fly = fly; document.documentElement.classList.add("dragging");
    try { bank.setPointerCapture(hand.id); } catch { /* the pointer is already gone */ }
    if (own) board.cell(name).classList.add("gone");
    tell("Let go where it should stand.");
  }
  /** The order in which this piece comes to stand nearest to here, the others as little moved as may be. */
  function nearest(cx, cy) {
    const rest = list.filter((n) => n !== hand.name), was = board.place(board.here(list)).spots; let best = null, least = Infinity;
    for (let i = 0; i <= rest.length; i++) {
      const names = [...rest.slice(0, i), hand.name, ...rest.slice(i)], { spots } = board.place(board.here(names)), s = spots.get(hand.name);
      let cost = Math.hypot((s.x + s.w / 2) * board.PITCH - 6 - cx, (s.y + s.h / 2) * board.PITCH - 6 - cy);
      for (const n of rest) { const a = was.get(n), b = spots.get(n); if (a && b) cost += (Math.abs(a.x - b.x) + Math.abs(a.y - b.y)) * .5; }
      if (cost < least - .01) [least, best] = [cost, names];
    }
    return best;
  }
  addEventListener("pointermove", (e) => {
    if (!hand || e.pointerId !== hand.id) return;
    if (!hand.fly) { if (Math.hypot(e.clientX - hand.x, e.clientY - hand.y) < FAR) return; begin(); if (!hand.fly) { hand = null; return; } }
    const x = hand.box.left + e.clientX - hand.x, y = hand.box.top + e.clientY - hand.y, r = bank.getBoundingClientRect();
    hand.fly.style.transform = `translate(${x}px, ${y}px) scale(1.04)`;
    const over = e.clientX > r.left - 24 && e.clientX < r.right + 24 && e.clientY > r.top - 24 && e.clientY < r.bottom + 24;
    const next = over ? nearest(x + hand.box.width / 2 - r.left, y + hand.box.height / 2 - r.top) : hand.before;
    if (next.join() === list.join()) return;
    list = next; if (list.includes(hand.name)) board.cell(hand.name).classList.add("gone");
    show(list, { glide: true, order: false });
  }, { signal });
  async function drop(back = false) {
    if (!hand) return;
    const { fly, name, before } = hand;
    if (!fly) { hand = null; return; }
    if (back && list.join() !== before.join()) { list = [...before]; show(list, { glide: true, order: false }); }
    quietUntil = performance.now() + 60;
    document.documentElement.classList.remove("dragging");
    const c = board.cell(name), stays = list.includes(name), to = stays ? c.getBoundingClientRect() : hand.box, moved = list.join() !== before.join();
    hand = null;
    // Kept before it has landed: Esc, Done or the end of the panel may come in the meantime.
    show(list, {}); tell(stays && moved ? `${PIECES[name].name} is at its new place.` : HINT);
    if (moved) keep();
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) await fly.animate({ transform: `translate(${to.left}px, ${to.top}px)`, opacity: stays ? 1 : 0 }, { duration: HOME_MS, easing: "cubic-bezier(.2, .8, .2, 1)", fill: "forwards" }).finished.catch(() => {});
    fly.remove(); if (hand?.name !== name) c.classList.remove("gone"); // unless it was taken up again on its way
  }
  addEventListener("pointerup", (e) => { if (e.pointerId === hand?.id) drop(); }, { signal });
  addEventListener("pointercancel", (e) => { if (e.pointerId === hand?.id) drop(true); }, { signal });

  // ---------- begin and end ----------
  const ground = el("canvas", { class: "paper", "aria-hidden": "true" });
  /** The wallpaper under the sheet, at its own place on the screen and as soft and strong in colour as through glass: this part of the
   *  window has no picture of what lies behind. Half the size is enough. Without it the sheet is plain. */
  async function paper() {
    let img;
    try {
      const a = await fetch(wallUrl(Date.now()));
      if (!a.ok) return;
      img = await createImageBitmap(await a.blob());
    } catch { return; }
    const at = live ? { left: (screen.availLeft ?? 0) + screen.availWidth - EDGE - PANEL - GAP - w, top: TOP } : gallery.getBoundingClientRect();
    const [W, H] = live ? [screen.width, screen.height] : [innerWidth, innerHeight], k = Math.max(W / img.width, H / img.height), g = ground.getContext("2d");
    if (!ended) {
      ground.width = Math.ceil(w / 2); ground.height = Math.ceil(room / 2);
      g.filter = `blur(${SOFT / 2}px) saturate(1.9)`; g.scale(.5, .5);
      g.drawImage(img, (W - img.width * k) / 2 - at.left, (H - img.height * k) / 2 - at.top, img.width * k, img.height * k);
      const flat = !live && new URLSearchParams(location.search).get("behind");
      if (flat) { g.filter = "none"; g.fillStyle = flat; g.fillRect(0, 0, w, room); }
      gallery.prepend(ground); shade();
    }
    img.close();
  }
  /** The plates are as light as the white words on them allow: the lighter the sheet, the more shade they get. */
  function shade() {
    const small = el("canvas", { width: 12, height: 12 }), g = small.getContext("2d");
    g.drawImage(ground, 0, 0, 12, 12);
    const d = g.getImageData(0, 0, 12, 12).data; let top = 0;
    for (let i = 0; i < d.length; i += 4) top = Math.max(top, .3 * d[i] + .59 * d[i + 1] + .11 * d[i + 2]);
    const sheet = 255 * VEIL + top * (1 - VEIL);
    const dim = Math.max(.2, Math.min(.5, (sheet - PLATE) / (sheet - 16)));
    gallery.style.setProperty("--dim", dim.toFixed(3));
    // The soft shade behind the words does the rest, as on the pieces: see popup.js.
    gallery.style.setProperty("--pale", Math.max(0, Math.min(1, (sheet - (sheet - 16) * dim - PLATE + 30) / 30)).toFixed(2));
  }
  function finish() {
    if (ended) return;
    drop(true); halt(); ctx.beside(null); board.end();
  }
  function halt() {
    ended = true; stop.abort(); hand?.fly?.remove(); hand = null; document.querySelectorAll("body > .fly").forEach((n) => n.remove());
    document.documentElement.classList.remove("dragging"); bank.classList.remove("editing"); bank.removeAttribute("role"); bank.removeAttribute("aria-label"); tip.remove();
    list.forEach((n) => { undress(n); board.cell(n).classList.remove("gone"); });
  }
  const theme = () => { const t = board.theme(); gallery.dataset.tone = t; };
  bank.classList.add("editing"); bank.setAttribute("role", "group"); bank.setAttribute("aria-label", "Controls, being edited"); bank.after(tip);
  theme(); show(list, {}); filter();
  if (live) paper();
  ctx.beside(gallery, w, room).then(() => { if (!ended) { if (!live) paper(); field.focus({ focusVisible: false }); } });

  return {
    theme,
    keys(e) {
      if (e.key === "Escape") {
        if (hand?.fly) drop(true); else if (query) { query = field.value = ""; filter(); field.focus(); } else finish();
        return true;
      }
      const c = document.activeElement?.closest?.(".spot"), name = c && bank.contains(c) && c.dataset.name;
      if (!name) return false;
      if (e.key === "Delete" || e.key === "Backspace") { remove(name); return true; }
      const by = e.altKey && { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key];
      if (by) { shift(name, by); return true; }
      return false;
    },
    outside(e) { if (!bank.contains(e.target)) finish(); return true; },
    stop: halt,
  };
}

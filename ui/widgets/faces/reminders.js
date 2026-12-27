// Reminders: one list, the same in every widget. What was asked for is shown at once and taken back when the app says no.
import { el, ic, setText } from "../kit.js";
import { sign as drawn } from "../signs.js";

const ROWS = { s: 4, m: 4, l: Infinity }, STAY = 2000, FOLD = 180, LONGEST = 500;
const SAMPLE = ["Buy milk and bread", "Call Sam about Friday", "Water the plants", "Book the dentist", "Return the library books", "Pay the phone bill"].map((text, i) => ({ id: "p" + i, text, done: 0 }));
const calm = matchMedia("(prefers-reduced-motion: reduce)");
let ids = 0;

function make(ctx) {
  const { size } = ctx, big = size === "l";
  const wish = new Map();   // id -> { to: { done?, text?, gone? }, turn, ok }: asked for, not yet in the list that came
  const stay = new Map();   // id -> timer of a row that was just ticked
  const rows = new Map();   // id -> { id, node, box, text }
  let given = [], turn = 0, queue = Promise.resolve(), toEnd = false, edit = null, begun = false, dead = false;

  const count = el("span", { class: "r-count" }), more = el("span", { class: "sr" }), name = el("b", { class: "r-name" }, "Reminders");
  const sign = el("span", { class: "r-sign" }, drawn("list")), list = el("ul", { class: "r-list", "aria-label": "Reminders" });
  const none = el("p", { class: "r-none", role: "status" }), field = input("New Reminder", { placeholder: "New Reminder" });
  const line = el("div", { class: "r-line", hidden: !big }, el("span", { class: "r-plus" }, ic("plus")), field);
  const plus = el("button", { class: "r-add", type: "button", "aria-label": "New Reminder", title: "New Reminder", onclick: () => { show(true); field.focus(); } }, ic("plus"));
  const main = [line, list, none], node = el("div", { class: "r-all" }, ...big ? [el("header", {}, count, name, sign), list, none, line]
    : size === "m" ? [el("header", {}, sign, plus, count, name, more), el("div", { class: "r-main" }, ...main)]
    : [el("header", {}, name, plus, count, more), ...main]);

  function input(label, props) { return el("input", { class: "r-field", type: "text", maxlength: LONGEST, spellcheck: "false", autocomplete: "off", dir: "auto", "aria-label": label, ...props }); }
  const now = () => given.map((r) => ({ ...r, ...wish.get(r.id)?.to })).filter((r) => !r.gone);
  const find = (id) => now().find((r) => r.id === id);
  const ask = (sentence, args) => ctx.act(sentence, "widgets_do", args);

  // ---------- the list ----------
  function take(l) {
    given = l ?? [];
    for (const [id, w] of wish) { const r = given.find((x) => x.id === id); if (!r || w.ok || (!w.to.gone && Object.entries(w.to).every(([k, v]) => k === "done" ? !!r.done === !!v : r[k] === v))) wish.delete(id); }
    sync();
  }
  /** A row that is done now, here or in another widget, stays for two seconds. */
  function sync() {
    for (const r of now()) {
      if (!r.done) { clearTimeout(stay.get(r.id)); stay.delete(r.id); }
      else if (rows.has(r.id) && !stay.has(r.id) && !dead) stay.set(r.id, setTimeout(() => { stay.delete(r.id); draw(); }, STAY));
    }
    draw();
  }
  function draw() {
    const all = now().filter((r) => !r.done || stay.has(r.id)), shown = all.slice(0, ROWS[size] - (!big && !line.hidden)), open = all.filter((r) => !r.done).length, rest = open - shown.filter((r) => !r.done).length;
    setText(count, String(open)); count.setAttribute("aria-label", `${open} open`); setText(more, rest > 0 ? `${rest} more` : "");
    const move = begun && !calm.matches && node.isConnected, was = move && new Map([...rows].map(([id, r]) => [id, r.node.offsetTop])), had = rows.size; let lost = -1, fresh = false;
    for (const [id, r] of rows) if (!shown.some((x) => x.id === id)) {
      if (r.node.contains(document.activeElement)) lost = [...list.children].indexOf(r.node);
      rows.delete(id); if (edit?.id === id) edit = null; leave(r, move && !all.some((x) => x.id === id));   // no room for it: gone at once
    }
    shown.forEach((r, i) => {
      let row = rows.get(r.id); if (!row) { rows.set(r.id, row = build(r.id)); fresh = true; }
      setText(row.text, r.text); row.box.setAttribute("aria-checked", String(!!r.done)); row.node.classList.toggle("done", !!r.done);
      if (list.children[i] !== row.node) list.insertBefore(row.node, list.children[i] ?? null);
    });
    list.hidden = !shown.length; none.hidden = !!shown.length;
    setText(none, shown.length ? "" : "No Reminders");
    if (toEnd && fresh) { toEnd = false; list.scrollTop = list.scrollHeight; }
    if (lost >= 0) ([...rows.values()][Math.min(lost, rows.size - 1)]?.box ?? (big ? field : plus)).focus({ preventScroll: true });
    if (move) for (const [id, r] of rows) {
      const by = was.has(id) ? was.get(id) - r.node.offsetTop : 0;
      if (by) r.node.animate({ transform: [`translateY(${by}px)`, "none"] }, { duration: FOLD, easing: "ease-out" });
      else if (!was.has(id) && had) r.node.animate({ opacity: [0, 1] }, FOLD);
    }
    begun = true;
  }
  function leave(r, move) {
    if (!move) return r.node.remove();
    const top = r.node.offsetTop; r.node.inert = true; r.node.classList.add("gone"); r.node.style.top = top + "px"; list.append(r.node);
    r.node.animate({ opacity: [1, 0], transform: ["none", "scaleY(.3)"] }, { duration: FOLD, easing: "ease-out", fill: "forwards" }).onfinish = () => r.node.remove();
  }
  function build(id) {
    const label = "rem-" + ++ids, text = el("span", { class: "r-text", id: label, dir: "auto" });
    const box = el("button", { class: "r-box", type: "button", role: "checkbox", "aria-labelledby": label, onclick: () => tick(id) }, el("span", {}, ic("check")));
    const row = { id, box, text, node: el("li", { class: "r-row" }, box, text) };
    // The whole text as a tip, only where it is cut.
    text.addEventListener("pointerenter", () => { text.scrollWidth > text.clientWidth || text.scrollHeight > text.clientHeight + 2 ? text.title = text.textContent : text.removeAttribute("title"); });
    if (big) text.addEventListener("dblclick", (e) => { e.stopPropagation(); change(row); });
    return row;
  }

  // ---------- what the person does ----------
  const sending = new Map();
  async function want(id, to, sentence) {
    const mine = ++turn, all = { ...wish.get(id)?.to, ...to }, r = { ...given.find((x) => x.id === id), ...all }; wish.set(id, { to: all, turn: mine }); sync();
    // One after the other for each row, or a tick could land after its own take-back. One that has a newer one behind it is not needed.
    const say = () => wish.get(id)?.turn !== mine ? true : ask(sentence, to.gone ? { what: "forget", id } : { what: "remind", reminder: { id, text: r.text, done: r.done } });
    const sent = (sending.get(id) ?? Promise.resolve()).then(say); sending.set(id, sent); const ok = await sent; if (sending.get(id) === sent) sending.delete(id);
    const w = wish.get(id); if (w?.turn !== mine) return;
    if (ok) w.ok = true; else { wish.delete(id); if (!dead) sync(); }
  }
  function tick(id) { const r = find(id); if (r) want(id, { done: r.done ? 0 : Math.floor(Date.now() / 1000) }, r.done ? "The reminder could not be taken back." : "The reminder could not be ticked off."); }
  /** One after the other, so that three quick ones keep their order. */
  function add() {
    const text = field.value.trim(); field.value = ""; if (!text) return; toEnd = true;
    queue = queue.then(async () => { if (await ask("The reminder could not be added.", { what: "remind", reminder: { id: "", text, done: 0 } }) || dead) return; toEnd = false; show(true); field.value = field.value ? `${text} ${field.value}` : text; });
  }
  function show(yes) { if (big || line.hidden === !yes) return; line.hidden = !yes; plus.setAttribute("aria-expanded", String(yes)); draw(); }
  function change(row) {
    const r = find(row.id); if (!r || r.done || edit || ctx.preview) return;
    const f = input("Edit reminder", { value: r.text }), mine = edit = { id: row.id, end };
    function end(save, key) {
      if (edit !== mine) return; edit = null; const text = f.value.trim(); f.replaceWith(row.text); if (key) row.box.focus();
      if (save && text && text !== r.text) want(row.id, { text }, "The reminder could not be changed."); else if (save && key && !text) want(row.id, { gone: true }, "The reminder could not be removed.");
    }
    f.addEventListener("keydown", (e) => { if (e.isComposing) return; if (e.key === "Enter" || e.key === "Escape") { e.preventDefault(); end(e.key === "Enter", true); } });
    f.addEventListener("blur", () => end(true)); row.text.replaceWith(f); f.focus(); f.select();
  }
  field.addEventListener("keydown", (e) => {
    if (e.isComposing) return;
    if (e.key === "Enter") { e.preventDefault(); add(); }
    else if (e.key === "Escape") { e.preventDefault(); if (field.value) field.value = ""; else if (big) field.blur(); else { show(false); plus.focus(); } }
  });
  field.addEventListener("blur", () => { if (!field.value.trim() && document.hasFocus()) show(false); });
  // The page around us chooses, opens and deletes files with these keys.
  node.addEventListener("keydown", (e) => {
    if (e.key === "Tab" || (e.key === "Escape" && !e.defaultPrevented)) return; e.stopPropagation();
    const all = [...rows.values()], i = all.findIndex((r) => r.box === e.target);
    if (e.key === "F2" && i >= 0 && big) { e.preventDefault(); change(all[i]); }
    if (!/^(Arrow(Up|Down)|Home|End)$/.test(e.key) || (i < 0 && !(e.target === field && e.key === "ArrowUp" && big))) return; e.preventDefault();
    const to = { ArrowUp: i < 0 ? all.length - 1 : i - 1, ArrowDown: i + 1, Home: 0, End: all.length - 1 }[e.key]; (all[to]?.box ?? (to > 0 && big ? field : e.target)).focus();
  });

  if (ctx.preview) take(SAMPLE); else ctx.on("reminders", take);
  // What is written and not yet added is added: closing loses nothing.
  return { node, stop() { edit?.end(true); if (!ctx.preview) add(); dead = true; for (const t of stay.values()) clearTimeout(t); stay.clear(); } };
}

export const reminders = { kind: "reminders", name: "Reminders", says: "Things to do, to tick off.", sizes: ["s", "m", "l"], make };

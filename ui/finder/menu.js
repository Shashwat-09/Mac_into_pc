// Menus inside the Finder window: context menus and those under the toolbar buttons. One at a time, with one level below.
// A row: { label, sign or dot (the name of a tag), key, run, off, on (a check: true or false), sub: rows } | null (a line)
//   | { node } (something of its own, such as a slider) | { tags: [{ name, on, run }] } (coloured dots beside each other)
import { glyph } from "../icons.js";
import { hasLine, lineSign } from "./folders.js";

export const el = (tag, cls = "", text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
/** A sign: from our font, or one of the drawn ones. */
export const sign = (name, cls = "") => {
  if (hasLine(name)) { const s = lineSign(name); if (cls) s.classList.add(cls); return s; }
  const i = el("i", "ic " + cls, glyph(name)); i.setAttribute("aria-hidden", "true"); return i;
};

let open = null;   // { root, sub, from, back, away }
export const menuOpen = () => !!open;
export function closeMenu(focusBack = true) {
  if (!open) return;
  const m = open; open = null; m.stop.abort();
  m.closed?.(); m.from?.setAttribute("aria-expanded", "false");
  for (const x of [m.root, m.sub?.box]) if (x) { x.classList.add("away"); x.inert = true; setTimeout(() => x.remove(), 110); }
  if (focusBack) m.back?.focus?.({ preventScroll: true });
}

const ROW = ".row, .tagrow button";
const rowsOf = (box) => [...box.querySelectorAll(":scope > .row:not([aria-disabled='true']), :scope > .sizer input, :scope > .tagrow button")];
/** A coloured dot that stands for a tag. */
export const dot = (name) => { const i = el("i", "tdot"); i.dataset.tag = name.toLowerCase(); i.setAttribute("aria-hidden", "true"); return i; };
function tagRow(tags) {
  const box = el("div", "tagrow"); box.setAttribute("role", "group"); box.setAttribute("aria-label", "Tags");
  for (const t of tags) {
    const b = el("button"); b.type = "button"; b.tabIndex = -1; b.dataset.tag = t.name.toLowerCase(); b.title = t.on ? `Remove \u201c${t.name}\u201d` : `Add \u201c${t.name}\u201d`; b.item = { label: t.name, run: t.run };
    b.setAttribute("role", "menuitemcheckbox"); b.setAttribute("aria-checked", !!t.on); b.setAttribute("aria-label", t.name); box.append(b);
  }
  return box;
}
/** The words of a row. A name in it stands for itself: its direction of writing must not turn the rest around. */
const words = (r) => {
  const s = el("span", "cut"), i = r.name ? r.label.indexOf(r.name) : -1; if (i < 0) { s.textContent = r.label; return s; }
  s.append(r.label.slice(0, i), el("bdi", "", r.name), r.label.slice(i + r.name.length)); return s;
};
function build(rows, label) {
  const box = el("div", "menu pop-menu"); box.setAttribute("role", "menu"); box.setAttribute("aria-label", label); box.tabIndex = -1;
  const signs = rows.some((r) => r?.sign || r?.dot), checks = rows.some((r) => r && "on" in r); box.classList.toggle("checks", checks);
  // Lines at the ends or two in a row say nothing.
  rows.filter((r, i, all) => r || (i && all[i - 1] && all.slice(i).some(Boolean))).forEach((r) => {
    if (!r) { const l = el("div", "rule"); l.setAttribute("role", "separator"); return box.append(l); }
    if (r.node) return box.append(r.node);
    if (r.tags) return box.append(tagRow(r.tags));
    const b = el("button", "row"); b.type = "button"; b.tabIndex = -1;
    b.setAttribute("role", "on" in r ? "menuitemcheckbox" : "menuitem");
    if ("on" in r) b.setAttribute("aria-checked", !!r.on);
    if (checks) b.append(r.on ? sign("check", "tick") : el("i", "ic tick"));
    if (signs) b.append(r.dot ? dot(r.dot) : r.sign ? sign(r.sign, "sg") : el("i", "ic sg"));
    b.append(words(r));
    if (r.sub) { b.setAttribute("aria-haspopup", "menu"); b.append(sign("right", "end more")); }
    else if (r.key) b.append(el("span", "end", r.key));
    if (r.key) b.setAttribute("aria-keyshortcuts", r.key.replaceAll("Ctrl", "Control").replace("Del", "Delete"));
    if (r.off) b.setAttribute("aria-disabled", "true");
    b.item = r; box.append(b);
  });
  return box;
}
/** So far to the right and down a menu may lie. The window of the panel ends outside of the screen, so there it is less than the window. */
export const page = { right: () => innerWidth, low: () => innerHeight };
function put(box, x, y, { right = null, above = null } = {}) {
  document.body.append(box);
  const w = box.offsetWidth, h = box.offsetHeight, W = page.right(), H = page.low();
  box.style.maxHeight = H - 12 + "px";
  if (x + w > W - 6) x = right != null ? right - w : x - w;
  if (y + h > H - 6) y = above != null && above - h > 6 ? above - h : H - 6 - h;
  box.style.left = Math.max(6, Math.min(x, W - w - 6)) + "px"; box.style.top = Math.max(6, y) + "px";
}
const shutSub = () => { const s = open?.sub; if (!s) return; s.box.remove(); s.row.classList.remove("hot"); s.row.setAttribute("aria-expanded", "false"); open.sub = null; };
function openSub(row, first) {
  if (open.sub?.row === row) { if (first) rowsOf(open.sub.box)[0]?.focus(); return; }
  shutSub();
  const box = build(row.item.sub, row.item.label), r = row.getBoundingClientRect();
  open.sub = { box, row }; box.classList.toggle("here", open.root.classList.contains("here")); row.classList.add("hot"); row.setAttribute("aria-expanded", "true");
  put(box, r.right + 2, r.top - 5, { right: r.left - 2 }); wire(box);
  if (first) rowsOf(box)[0]?.focus();
}
const pick = (row) => { if (row.item.sub) return openSub(row, true); const { run } = row.item; closeMenu(); run?.(); };
function wire(box) {
  box.addEventListener("click", (e) => { const r = e.target.closest(ROW); if (r && r.getAttribute("aria-disabled") !== "true") pick(r); });
  box.addEventListener("pointermove", (e) => {
    const r = e.target.closest(ROW); if (!r || r === document.activeElement) return;
    if (box === open?.root && open.sub && open.sub.row !== r) shutSub();
    if (r.getAttribute("aria-disabled") === "true") return box.focus({ preventScroll: true });
    r.focus({ preventScroll: true }); if (r.item.sub) openSub(r);
  });
  box.addEventListener("contextmenu", (e) => { e.preventDefault(); e.stopPropagation(); });
}
function keys(e) {
  if (!open) return;
  const inSub = open.sub?.box.contains(document.activeElement), box = inSub ? open.sub.box : open.root;
  if (e.target.matches?.("input") && !["Escape", "ArrowUp", "ArrowDown", "Tab"].includes(e.key)) return e.stopPropagation();   // left and right move the slider
  const rows = rowsOf(box), at = rows.indexOf(document.activeElement), go = (i) => rows.at(i)?.focus();
  // Dots beside each other are one line for up and down; left and right go from one to the next.
  const line = (r) => r?.closest(".tagrow") ?? r, down = (d) => { let i = at; do i += d; while (rows[i] && line(rows[i]) === line(rows[at])); return i; };
  e.stopPropagation();
  if (e.key === "Escape") closeMenu();
  else if (e.key === "ArrowDown") go(at < 0 || down(1) >= rows.length ? 0 : down(1));
  else if (e.key === "ArrowUp") go(at < 0 || down(-1) < 0 ? -1 : down(-1));
  else if (["ArrowLeft", "ArrowRight"].includes(e.key) && rows[at]?.closest(".tagrow")) { const next = rows[at + (e.key === "ArrowLeft" ? -1 : 1)]; if (line(next) === line(rows[at])) next.focus(); }
  else if (e.key === "Home") go(0); else if (e.key === "End") go(-1);
  else if (e.key === "ArrowRight") { if (rows[at]?.item?.sub) openSub(rows[at], true); }
  else if (e.key === "ArrowLeft") { if (inSub) { const r = open.sub.row; shutSub(); r.focus(); } }
  else if (e.key === "Enter" || e.key === " ") { if (rows[at]) pick(rows[at]); }
  else if (e.key === "Tab") closeMenu();
  else if (e.key.length === 1 && !e.ctrlKey && !e.altKey) { const n = rows.length, t = e.key.toLowerCase(); for (let i = 1; i <= n; i++) { const r = rows[(at + i + n) % n]; if (r.item?.label.toLowerCase().startsWith(t)) { r.focus(); break; } } }
  else return;
  e.preventDefault();
}
/** `at`: { x, y } or the button it hangs under. `closed` is called when it goes. */
export function openMenu(rows, at, label = "Menu", closed = null) {
  const from = at instanceof Element ? at : null, again = from && open?.from === from;
  const back = open?.back ?? document.activeElement; closeMenu(false);
  if (again) { closed?.(); return void back?.focus?.({ preventScroll: true }); }
  const root = build(rows, label), stop = new AbortController(), o = { signal: stop.signal, capture: true };
  open = { root, from, back, stop, closed, sub: null };
  if (from) { const r = from.getBoundingClientRect(); from.setAttribute("aria-expanded", "true"); put(root, r.left, r.bottom + 6, { right: r.right, above: r.top - 6 }); }
  else { root.classList.add("here"); put(root, at.x, at.y, { right: at.x }); }
  wire(root); root.focus({ preventScroll: true });
  addEventListener("pointerdown", (e) => { if (!e.target.closest?.(".pop-menu") && !(from && from.contains(e.target))) closeMenu(); }, o);
  addEventListener("keydown", keys, o); addEventListener("blur", (e) => { if (e.target === window) closeMenu(false); }, o); addEventListener("resize", () => closeMenu(false), o);
  addEventListener("wheel", (e) => { if (!e.target.closest?.(".pop-menu")) closeMenu(); }, { ...o, passive: true });
}

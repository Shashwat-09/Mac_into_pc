// Tabs, crumbs and the line of facts. The toolbar buttons themselves are in finder.html, wired in finder.js.
import { el, sign } from "./menu.js";
import { folderIcon } from "./folders.js";

const nice = new Intl.NumberFormat("en");
/** Sizes as the Mac counts them: 1 KB is 1,000 bytes. */
export function bytes(n) {
  if (n == null) return "--";
  if (n < 1000) return n === 1 ? "1 byte" : `${n} bytes`;
  let i = -1; do { n /= 1000; i++; } while (n >= 999.5 && i < 4);
  return `${i === 0 || n >= 100 ? Math.round(n) : n.toFixed(i > 1 && n < 10 ? 2 : 1).replace(/\.?0+$/, "")} ${["KB", "MB", "GB", "TB", "PB"][i]}`;
}
export const count = (n, one = "item") => `${nice.format(n)} ${n === 1 ? one : one + "s"}`;

/** app: { pick(tab), close(tab), add(), menu(tab, x, y), move(from, to) } */
export function createTabs(row, app) {
  const list = row.querySelector(".tablist");
  function show(tabs, now) {
    row.hidden = tabs.length < 2;
    const held = list.contains(document.activeElement);
    list.replaceChildren(...tabs.map((t) => {
      const b = el("div", "ftab"), name = el("button", "name"), x = el("button", "x"); b.tab = t; b.dataset.drop = t.folder?.path ?? t.path; b.draggable = false;
      name.type = x.type = "button"; name.setAttribute("role", "tab"); name.setAttribute("aria-selected", t === now); name.tabIndex = t === now ? 0 : -1; name.append(el("span", "cut", t.title)); name.title = t.title;
      x.setAttribute("aria-label", `Close tab ${t.title}`); x.tabIndex = -1; x.append(sign("close")); b.append(x, name); return b;
    }));
    if (held) list.querySelector("[aria-selected='true']")?.focus();
  }
  row.querySelector(".add").addEventListener("click", app.add);
  list.addEventListener("click", (e) => { const b = e.target.closest(".ftab"); if (b) e.target.closest(".x") ? app.close(b.tab) : app.pick(b.tab); });
  list.addEventListener("auxclick", (e) => { const b = e.target.closest(".ftab"); if (b && e.button === 1) app.close(b.tab); });
  list.addEventListener("contextmenu", (e) => { const b = e.target.closest(".ftab"); if (b) { e.preventDefault(); e.stopPropagation(); app.menu(b.tab, e.clientX, e.clientY); } });
  list.addEventListener("keydown", (e) => { const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (!d || e.ctrlKey || e.altKey) return; const all = [...list.children], at = all.indexOf(e.target.closest(".ftab")), to = all[at + d]; e.preventDefault(); e.stopPropagation(); if (to) app.pick(to.tab); });
  return { show };
}

/** app: { go(path), menu(crumb, x, y), sign(path): the sign of a place of ours, null for a folder } */
export function createFoot(foot, app) {
  const path = foot.querySelector(".crumbs"), text = foot.querySelector(".facts");
  let now = "";
  const more = el("span", "more", "\u2026"); more.append(sign("right", "sep"));
  /** In a path that is too long the folders fold from the drive on, first to their pictures, then into one "...". The last name, the
   *  chosen file, is cut only when nothing else is left. */
  const fit = () => {
    const all = [...path.querySelectorAll(".crumb")], front = all.slice(0, -1), over = () => path.scrollWidth > path.clientWidth + 1;
    for (const c of path.children) c.classList.remove("bare", "gone"); path.classList.remove("cutoff"); more.hidden = true;
    const fold = () => {
      if (!over()) return;
      for (const c of front) { if (!over()) return; c.classList.add("bare"); }
      for (const c of front) { if (!over()) return; more.hidden = false; c.classList.add("gone"); c.nextElementSibling.classList.add("gone"); }
      if (over()) path.classList.add("cutoff");
    };
    fold(); more.title = front.filter((c) => c.classList.contains("gone")).map((c) => c.crumb.name).join(" \u203a ");
    const first = all.find((c) => !c.classList.contains("gone")); for (const c of all) c.tabIndex = c === first ? 0 : -1;
  };
  function crumbs(list) {
    const key = JSON.stringify(list); if (key === now) return; now = key;
    path.replaceChildren(more, ...list.flatMap((c, i) => {
      const b = el("button", "crumb"), own = c.file ? null : app.sign(c.path), im = own ?? el("img"); b.type = "button"; b.dataset.path = c.path; if (!c.file) b.dataset.drop = c.path; b.crumb = c; b.title = c.name; b.tabIndex = i ? -1 : 0;
      if (!own) { im.alt = ""; im.width = im.height = 14; im.src = c.icon ?? folderIcon(c, 14); im.draggable = false; } b.append(im, el("span", "cut", c.name));
      return i ? [sign("right", "sep"), b] : [b];
    })); fit();
  }
  path.addEventListener("dblclick", (e) => { const b = e.target.closest(".crumb"); if (b?.crumb.path) app.go(b.crumb.path, b.crumb); });
  path.addEventListener("keydown", (e) => {
    const b = e.target.closest(".crumb"); if (!b || e.ctrlKey || e.altKey) return;
    const all = [...path.querySelectorAll(".crumb:not(.gone)")], d = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (e.key === "Enter" && !e.repeat) app.go(b.crumb.path, b.crumb); else if (d) all[all.indexOf(b) + d]?.focus(); else return;
    e.preventDefault(); e.stopPropagation();
  });
  path.addEventListener("contextmenu", (e) => { const b = e.target.closest(".crumb"); if (b) { e.preventDefault(); e.stopPropagation(); app.menu(b.crumb, e.clientX, e.clientY); } });
  new ResizeObserver(fit).observe(foot);
  return { crumbs, facts(t, free) { if (text.textContent !== t + free) { text.replaceChildren(t, el("span", "free", free)); } }, again() { now = ""; } };
}

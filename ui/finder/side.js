// The side: Recents and Shared, favorites, locations, tags. app: { go(path, {newTab}), eject(path), menu(place, x, y), width(px), has(path)?: false for a place that is left out }
import { el, sign, dot } from "./menu.js";

const SIGN = { recents: "clock", shared: "people", apps: "letter", desktop: "desk", documents: "file", downloads: "download", pictures: "photo", music: "music", videos: "film", home: "house", cloud: "sky", drive: "drive", usb: "usb", network: "globe", computer: "display", trash: "bin", folder: "folder" };
const OURS = { "mac_into_pc:recents": "recents", "mac_into_pc:shared": "shared", "mac_into_pc:apps": "apps", "mac_into_pc:trash": "trash", "mac_into_pc:computer": "computer" };
export const TAG = "mac_into_pc:tag:", tagOf = (path) => path?.startsWith(TAG) ? path.slice(TAG.length) : null;
/** The sign of a place of ours, null for a folder of a disk. */
export const signOf = (path) => tagOf(path) ? dot(tagOf(path)) : OURS[path] ? sign(SIGN[OURS[path]]) : null;
const norm = (p) => (p ?? "").replace(/\\+$/, "").toLowerCase(), BASE = 160;
/** The letter of a drive goes before a part of its name does (finder.css puts it on a line that nobody sees). */
const label = (name) => { const m = /^(.*\S)( \([a-z]:\))$/i.exec(name); if (!m) return el("span", "cut", name); const s = el("span", "both"); s.append(el("span", "cut", m[1]), el("span", "", m[2])); return s; };
const ours = (name, path) => ({ name, path, sign: OURS[path], eject: false });

export function createSide(aside, app) {
  const nav = aside.querySelector("nav"), edge = aside.querySelector(".edge");
  let here = null, drawn = "";
  const mark = () => {
    // One place is right: the exact one. A folder below a place lights nothing, as on the Mac.
    let done = false;
    for (const r of nav.querySelectorAll(".place")) { const on = !done && norm(r.dataset.path) === norm(here); done ||= on; on ? r.setAttribute("aria-current", "page") : r.removeAttribute("aria-current"); }
  };
  /** The places of Windows in the order of the Mac: the folder of the person stands with the drives. */
  const parts = (p, tags) => {
    const own = new Set(["mac_into_pc:recents", "mac_into_pc:shared", "mac_into_pc:trash"]), fav = p.favourites.filter((x) => !own.has(x.path)), far = (x) => ["home", "network"].includes(x.sign);
    return [
      ["", [ours("Recents", "mac_into_pc:recents"), ours("Shared", "mac_into_pc:shared")], true], ["Favorites", fav.filter((x) => !far(x)), true],
      ["Locations", [...p.cloud, ...fav.filter(far), ...p.drives.filter((x) => !own.has(x.path)), ours("Trash", "mac_into_pc:trash")]], ["Tags", tags.map((name) => ({ name, path: TAG + name, tag: true }))],
    ].map(([name, l, own]) => [name, app.has ? l.filter((x) => app.has(x.path)) : l, own]).filter(([, l]) => l.length);
  };
  function show(places, tags = []) {
    const all = parts(places, tags), now = JSON.stringify(all); if (now === drawn) return; drawn = now;
    const held = document.activeElement?.closest?.(".place")?.dataset.path;
    nav.replaceChildren(...all.map(([name, list, own], n) => {
      const s = el("section"), ul = el("ul");
      if (name) { const h = el("h2", "", name); h.id = "sect" + n; ul.setAttribute("aria-labelledby", h.id); s.append(h); } else ul.setAttribute("aria-label", "Recents and shared");
      for (const p of list) {
        const li = el("li"), b = el("button", "place wrow" + (own ? " own" : "")); b.type = "button"; b.dataset.path = b.dataset.drop = p.path; b.place = p;
        b.append(p.tag ? dot(p.name) : sign(SIGN[p.sign] ?? "folder"), label(p.name)); b.title = p.name; li.append(b);
        if (p.eject) { const e = el("button", "eject"); e.type = "button"; e.setAttribute("aria-label", `Eject ${p.name}`); e.title = "Eject"; e.append(sign("eject")); e.addEventListener("click", () => app.eject(p.path)); li.append(e); }
        ul.append(li);
      }
      s.append(ul); return s;
    }));
    mark();
    if (held) [...nav.querySelectorAll(".place")].find((b) => b.dataset.path === held)?.focus();
  }
  const enter = (b, newTab) => app.go(b.place.path, { newTab });
  nav.addEventListener("click", (e) => { const b = e.target.closest(".place"); if (b) enter(b, e.ctrlKey); });
  nav.addEventListener("auxclick", (e) => { const b = e.target.closest(".place"); if (b && e.button === 1) enter(b, true); });
  nav.addEventListener("contextmenu", (e) => { const b = e.target.closest(".place"); if (!b) return; e.preventDefault(); e.stopPropagation(); const r = b.getBoundingClientRect(); app.menu(b.place, e.clientX || r.left + 20, e.clientY || r.bottom); });
  nav.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.altKey || !["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
    const all = [...nav.querySelectorAll(".place")], at = all.indexOf(e.target); if (at < 0) return;
    e.preventDefault(); e.stopPropagation();
    all[e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : Math.max(0, Math.min(all.length - 1, at + (e.key === "ArrowDown" ? 1 : -1)))].focus();
  });

  // The edge: drag, arrows, double click for the normal width.
  const clamp = (n) => Math.round(Math.max(150, Math.min(320, n)));
  let w = BASE;
  const width = (n, save) => { w = clamp(n); document.documentElement.style.setProperty("--side-w", w + "px"); edge.setAttribute("aria-valuenow", w); if (save) app.width(w); };
  edge.addEventListener("pointerdown", (e) => {
    if (e.button) return; e.preventDefault(); edge.setPointerCapture(e.pointerId);
    const off = aside.offsetWidth - e.clientX, move = (m) => width(m.clientX + off), end = () => { edge.removeEventListener("pointermove", move); edge.classList.remove("held"); width(w, true); };
    edge.classList.add("held"); edge.addEventListener("pointermove", move); edge.addEventListener("lostpointercapture", end, { once: true });
  });
  edge.addEventListener("dblclick", () => width(BASE, true));
  edge.addEventListener("keydown", (e) => { const d = { ArrowLeft: -10, ArrowRight: 10 }[e.key]; if (d) { e.preventDefault(); e.stopPropagation(); width(w + d, true); } });
  return { show, here(path) { here = path; mark(); }, width };
}

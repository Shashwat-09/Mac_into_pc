// Force Quit: the apps with windows, and a button that ends the chosen one. The app asks first (`force_end` in app/src/menus.rs).
// The Finder is in the list too: it starts anew.
import { iconUrl, live, on, samples, sharp } from "../bridge.js";
import { lights } from "./copy.js";

export const title = "Force Quit Applications", width = 368, css = true;
const ROW = 22, LEAST = 7, MOST = 18, AIR = 1.2427;   // rows; the tile in the picture of an icon is smaller by AIR
const el = (tag, cls, text) => { const n = document.createElement(tag); if (cls) n.className = cls; if (text != null) n.textContent = text; return n; };
if (!live) {
  const P = new URLSearchParams(location.search), apps = ["Google Chrome", "Notes", "Terminal", ...(P.has("many") ? ["Calculator", "Calendar", "Discord", "Media Player", "Paint", "A program with a name that is much longer than this small window is wide", "Slack", "Spotify"] : [])];
  samples.force_list ??= () => P.has("fail") ? Promise.reject("Windows did not answer.") : [...apps.map((name) => ({ id: name, name, icon: `C:\\Apps\\${name.split(" ")[0]}.exe`, hung: P.has("hung") && name === "Terminal" })), { id: "finder", name: "Finder", icon: "C:\\Windows\\explorer.exe", hung: false }];
  samples.force_key ??= () => !P.has("nokey");
}

export async function show(page, _arg, { call, fit }) {
  document.body.classList.add("forcing");
  let apps = [], chosen = null, rows = LEAST, busy = false;
  const text = el("p", "say", "An app that has stopped answering can be ended here. Choose it and click Force Quit."); text.id = "say";
  const list = el("div", "apps"), oops = el("p", "oops"), foot = el("div", "end"), note = el("p", "note"), key = el("span", "", "Ctrl + Alt + Esc opens this window."), more = el("button", "link", "Task Manager\u2026"), go = el("button", "btn main");
  list.setAttribute("role", "listbox"); list.setAttribute("aria-label", "Apps that are open"); list.setAttribute("aria-describedby", "say"); list.tabIndex = 0;
  oops.setAttribute("role", "alert"); more.type = go.type = "button"; go.textContent = "Force Quit"; go.disabled = true;
  note.append(key, more); foot.append(note, go); page.replaceChildren(text, list, oops, foot);
  key.hidden = await call("force_key").catch(() => false) !== true;

  const draw = () => {
    list.replaceChildren(...apps.map((a, i) => {
      const r = el("div", "one" + (a.hung ? " hung" : "")), img = el("img"), on = a.id === chosen;
      r.id = "app" + i; r.dataset.id = a.id; r.setAttribute("role", "option"); r.setAttribute("aria-selected", String(on));
      img.src = iconUrl(a.icon, sharp(14.5 * AIR)); img.alt = ""; img.draggable = false;
      const name = el("span", "cut", a.name + (a.hung ? " (not responding)" : "")); name.title = a.name; r.append(img, name);
      if (on) list.setAttribute("aria-activedescendant", r.id);
      return r;
    }));
    if (chosen == null) list.removeAttribute("aria-activedescendant");
    list.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
    go.textContent = chosen === "finder" ? "Relaunch" : "Force Quit";
    go.disabled = busy || chosen == null;
  };
  const choose = (id) => { if (busy || id == null) return; chosen = id; oops.textContent = ""; draw(); };
  const size = () => { list.style.height = rows * ROW + 3 + "px"; };
  const load = async () => {
    const was = apps.findIndex((a) => a.id === chosen);
    try { apps = await call("force_list"); if (oops.dataset.of === "list") oops.textContent = ""; }
    catch { oops.dataset.of = "list"; oops.textContent = "The open apps are not known right now. Close this window and try again."; return; }
    // The Finder first: a quick Enter does no harm to anybody's work.
    if (!apps.some((a) => a.id === chosen)) chosen = (apps.find((a) => a.hung) ?? (was < 0 ? apps.find((a) => a.id === "finder") : apps[Math.min(was, apps.length - 1)]))?.id ?? null;
    draw();
  };
  const end = async () => {
    if (busy || chosen == null) return;
    busy = true; oops.textContent = ""; oops.dataset.of = "end"; go.disabled = true;
    try { await call("force_end", { id: chosen }); } catch (e) { oops.textContent = typeof e === "string" ? e : "This app could not be ended."; }
    busy = false;
    await load(); list.focus({ focusVisible: false });
  };
  list.addEventListener("pointerdown", (e) => choose(e.target.closest(".one")?.dataset.id));
  list.addEventListener("dblclick", (e) => { if (e.target.closest(".one")) end(); });
  let typed = "", at = 0;
  list.addEventListener("keydown", (e) => {
    const i = apps.findIndex((a) => a.id === chosen), to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: apps.length - 1, PageDown: i + rows, PageUp: i - rows }[e.key];
    if (to != null) { e.preventDefault(); choose(apps[Math.max(0, Math.min(apps.length - 1, to))]?.id); }
    else if (e.key === "Enter") { e.preventDefault(); if (!e.repeat) end(); }
    else if (e.key.length === 1 && !e.ctrlKey && !e.altKey) { typed = (e.timeStamp - at < 900 ? typed : "") + e.key.toLowerCase(); at = e.timeStamp; choose(apps.find((a) => a.name.toLowerCase().startsWith(typed))?.id); }
  });
  go.addEventListener("click", end);
  more.addEventListener("click", async () => { oops.textContent = ""; oops.dataset.of = "end"; try { await call("launch", { target: "taskmgr.exe" }); } catch { oops.textContent = "Task Manager did not open."; } });
  // The green button makes the list as long as it needs to be, and back.
  lights("", null, { label: "Zoom", sign: "zoom", run: () => { rows = rows > LEAST ? LEAST : Math.max(LEAST, Math.min(MOST, apps.length)); size(); fit(); } });
  size(); await load(); list.focus({ focusVisible: false });
  let late = 0;
  on("windows-changed", () => { clearTimeout(late); if (!busy) late = setTimeout(load, 250); });
}

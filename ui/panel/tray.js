// Tray: every icon that programs have put there, by name. A click goes to the program, whose own menu then needs the place.
import { trayUrl } from "../bridge.js";
import { act, close, el, ic, KEEP, quiet, setText, sharpen } from "./parts.js";
import { menuOf, rule } from "./menu.js";

const DOUBLE_MS = 250; // a first click waits this long: with a second one it is a double click

export default async function tray(ctx) {
  const first = await quiet("tray_items");
  const list = el("div", { class: "rows", role: "group" }), none = el("p", { class: "none" });
  const rows = new Map(); // id -> { node, v }: a row stays the same element, so focus and hover survive a change
  let timer = 0;
  const align = () => sharpen(list, ".row > img"), moved = new ResizeObserver(align);
  moved.observe(list);

  async function send(node, id, button) {
    clearTimeout(timer); timer = 0;
    if (await act(node, "The program did not respond.", "tray_click", { id, button })) close();
  }
  function row(id) {
    const node = el("button", { class: "row", role: "menuitem", tabindex: "-1", "data-row": true, "data-key": id }, "", el("span", { class: "cut" }));
    node.addEventListener("click", (e) => {
      if (!e.detail) return send(node, id, "left"); // a key
      if (e.detail === 2) return send(node, id, "double");
      if (e.detail > 2) return;
      clearTimeout(timer); timer = setTimeout(send, DOUBLE_MS, node, id, "left");
    });
    node.addEventListener("contextmenu", () => send(node, id, "right")); // also Shift+F10 and the menu key
    return { node, v: null };
  }
  function update(items) {
    const had = document.activeElement, all = () => [...list.querySelectorAll(".row")], index = all().indexOf(had);
    for (const [id, r] of rows) if (!items.some((t) => t.id === id)) { r.node.remove(); rows.delete(id); }
    let at = all()[0] ?? null;
    for (const t of items) {
      if (!rows.has(t.id)) rows.set(t.id, row(t.id));
      const r = rows.get(t.id), tip = t.tip || t.exe.split("\\").pop().replace(/\.exe$/i, "");
      setText(r.node.lastChild, tip.split("\n")[0]); r.node.title = tip;
      if (r.v !== t.v) {
        r.v = t.v;
        const img = el("img", { onload: align, src: trayUrl(t.id, t.v), alt: "", draggable: "false" });
        img.addEventListener("error", () => img.replaceWith(ic("apps")));
        r.node.firstChild.replaceWith(img);
      }
      if (at === r.node) { do at = at.nextElementSibling; while (at && !at.matches(".row")); } // a sentence may stand between
      else list.insertBefore(r.node, at);
    }
    if (index >= 0 && document.activeElement !== had) (had.isConnected ? had : all()[Math.min(index, items.length - 1)])?.focus({ preventScroll: true });
    list.hidden = !items.length; none.hidden = !!items.length;
    setText(none, "No tray icons.");
  }
  if (first === KEEP) { list.hidden = true; none.textContent = "The tray could not be read."; } else update(first);

  const more = { events: { "tray-changed": (t) => update(t ?? []) }, stop: () => { clearTimeout(timer); moved.disconnect(); } };
  if (!ctx.from) return menuOf("Tray", [list, none], more);
  // Out of a piece of the Control Center: there is a way back.
  return menuOf("Tray", [el("button", { class: "row", role: "menuitem", tabindex: "-1", "data-row": true, "data-key": "back", onclick: () => ctx.go(ctx.from) }, ic("back"), el("span", { class: "cut" }, "Control Center")), rule(), list, none], more);
}

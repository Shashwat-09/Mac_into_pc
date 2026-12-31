// What opens in place of the pieces: a glass sheet with a head, a switch and rows, one for Wi-Fi, one for Bluetooth, one for the display.
// Sound has more to do and is a view of its own (../sound.js) in the same clothes.
import { does, el, ic, invoke, KEEP, quiet } from "../parts.js";
import { sign as signOf } from "./pieces.js";

export const page = (what) => does("Windows settings could not open.", "launch", { target: "ms-settings:" + what });
const DEVICES = { headphones: "headphones", mouse: "hand", keyboard: "keyboard", phone: "phone", pen: "text", gamepad: "gamepad" };

/** One line: a disc with a sign, words, and at the end a word or nothing. */
export const line = (icon, label, run, { end = null, ...props } = {}) => el("button", { class: "row more-row", onclick: run, ...props }, el("span", { class: "round s" }, signOf(icon, 18)), el("span", { class: "cut" }, label), ...(end ? [end] : []));
export const plain = (label, run) => el("button", { class: "row more-row plain", onclick: run }, el("span", { class: "cut" }, label));
export const rule = () => el("div", { class: "rule", role: "separator" });
export const caption = (text, id) => el("h2", { class: "cap", ...(id && { id }) }, text);
/** Back, the name, and the switch. */
export const head = (title, back, end) => el("header", { class: "more-head" }, el("button", { class: "round s bare", "aria-label": "Back", title: "Back", onclick: back }, ic("back")), el("h1", { class: "cut" }, title), ...(end ? [end] : []));
const sheet = (title, ...kids) => el("section", { class: "cell more", role: "dialog", "aria-label": title }, ...kids);
const toggle = (d, name, label) => d.flip(name, el("button", { class: "switch", "aria-label": label }));

export const details = {
  // The same list and the same words as the sheet under the sign in the menu bar (app/src/native/bar/wifi.rs).
  wifi(d, back) {
    const list = el("div", { class: "nets" }), end = rule(), windows = does("The list of networks could not open.", "launch", { target: "ms-availablenetworks:" });
    let seen = null, was = "", on = null, from = 0, timer = 0, open = false, asking = false, way = null; // way: the network that was clicked, until when, and whether that failed
    const others = () => seen.nets.filter((n) => !n.known && !n.connected), known = () => seen.nets.filter((n) => n.known || n.connected);
    const says = (n) => way?.name === n.name ? way.failed ? "Couldn\u2019t Connect" : "Connecting\u2026" : "";
    function row(n) {
      const word = says(n), said = [n.name, word, n.connected && "connected", n.secure && "secured", `${n.bars} of 4 bars`].filter(Boolean).join(", ");
      return el("button", { class: "row more-row net-row", "data-net": n.name, "aria-label": said, title: n.name, "aria-disabled": n.connected && "true", onclick: (e) => n.connected ? null : n.known ? join(n) : windows(e) },
        el("span", { class: "round s fan" + (n.connected ? " on" : "") }, ...(n.bars < 4 ? [ic("wifi")] : []), ic(["wifi1", "wifi2", "wifi3", "wifi"][n.bars - 1])), el("span", { class: "cut" }, n.name), ...(word ? [el("span", { class: "end" }, word)] : n.secure ? [ic("lock")] : []));
    }
    /** The cable comes first, also while Wi-Fi is off. Without a socket there is no such row. */
    function cable() {
      if (seen?.ethernet == null) return [];
      const is = seen.ethernet;
      return [el("button", { class: "row more-row net-row", "data-net": "\0", "aria-label": `Ethernet, ${is ? "connected" : "not connected"}`, onclick: page("network-ethernet") },
        el("span", { class: "round s fan" + (is ? " on" : "") }, ic("ethernet")), el("span", { class: "cut" }, "Ethernet"), el("span", { class: "end" }, is ? "Connected" : "Not Connected"))];
    }
    function paint() {
      const grey = (text) => [el("p", { class: "none" }, text)], group = (name, nets) => nets.length ? [caption(name), el("div", { class: "some", role: "group", "aria-label": name }, ...nets.map(row))] : [];
      const looking = !seen || performance.now() - from < 4500, now = JSON.stringify([seen, on, looking, way]);
      if (now === was) return;
      was = now;
      const had = list.contains(document.activeElement) ? document.activeElement.dataset.net : null, at = list.querySelector(".some:last-child")?.scrollTop ?? 0;
      list.replaceChildren(...cable(), ...(seen?.state === "none" ? grey("No Wi-Fi Hardware") : seen?.state === "stopped" ? grey("The Wi-Fi Service Is Not Running") : !on ? [] : seen?.state === "refused" ? [...grey("Windows shows networks only when Location is on."), plain("Location Settings\u2026", page("privacy-location"))]
        : !seen?.nets.length ? grey(looking ? "Looking for Networks\u2026" : "No Networks Found") : [...group(known().length === 1 ? "Known Network" : "Known Networks", known()), ...group("Other Networks", others())]));
      end.hidden = !list.firstChild;
      const some = list.querySelector(".some:last-child"); if (some) some.scrollTop = at;
      if (had != null) [...list.querySelectorAll("[data-net]")].find((n) => n.dataset.net === had)?.focus({ preventScroll: true });
    }
    /** Reads the list, and again after about 1, 2.5 and 4.5 s, then every 10 s: only as long as the sheet is seen. */
    async function read(scan = false) {
      clearTimeout(timer);
      if (asking || !open || !list.isConnected) return;
      asking = true;
      if (scan) from = performance.now();
      const all = await quiet("wifi_networks", { scan });
      asking = false;
      if (all !== KEEP && all) seen = all;
      if (way && seen?.nets.some((n) => n.connected && n.name === way.name) && !seen.busy) way = null;
      if (way && !way.failed && performance.now() > way.until) way = { name: way.name, failed: true };
      paint();
      if (!open || !list.isConnected) return;
      const past = performance.now() - from, next = [1000, 2500, 4500].find((t) => t > past);
      timer = setTimeout(read, way && !way.failed ? 1000 : next ? next - past : 10000);
    }
    async function join(n) {
      if (says(n) && !way.failed) return;
      way = { name: n.name, until: performance.now() + 15000 }; paint();
      const mine = way;
      try { await invoke("wifi_join", { name: n.name }); } catch { if (way === mine) way = { name: n.name, failed: true }; }
      paint(); read();
    }
    d.watch((s, is) => { const now = is("wifi"); if (now === on) return; const first = on === null; on = now; way = null; paint(); if (!first) read(on); });
    const node = sheet("Wi-Fi", head("Wi-Fi", back, toggle(d, "wifi", "Wi-Fi")), list, end, plain("Wi-Fi Settings\u2026", page("network-wifi")));
    node.opened = () => { open = true; way = null; read(true); };
    // The panel leaves its page as it is when it closes.
    node.closed = () => { open = false; clearTimeout(timer); };
    return node;
  },
  bluetooth(d, back) {
    const list = el("div", {}), box = el("div", { hidden: true }, caption("Devices"), list);
    // Windows tells the charge of some devices only; the others are under "Bluetooth Settings".
    const ask = () => quiet("widget_devices").then((all) => {
      if (all !== KEEP) list.replaceChildren(...(all ?? []).map((v) => el("div", { class: "row more-row still" }, el("span", { class: "round s on" }, ic(DEVICES[v.kind] ?? "bluetooth")), el("span", { class: "cut", title: v.name }, v.name), el("span", { class: "end num" }, v.percent + "%"))));
      box.hidden = !list.firstChild;
    });
    let was = null;
    d.watch((s, on) => { const is = on("bluetooth"); if (is === was) return; was = is; if (is) ask(); else box.hidden = true; });
    return sheet("Bluetooth", head("Bluetooth", back, toggle(d, "bluetooth", "Bluetooth")), box, rule(), plain("Bluetooth Settings\u2026", page("bluetooth")));
  },
  display(d, back) {
    const flip = (name, icon, label) => d.flip(name, line(icon, label));
    return sheet("Display", head("Display", back), d.slide("brightness"), rule(), flip("dark", "darkmode", "Dark Mode"),
      line("nightlight", "Night Light\u2026", page("nightlight")), line("mirror", "Screen Mirroring\u2026", does("Windows could not look for screens.", "launch", { target: "ms-settings-connectabledevices:devicediscovery" })),
      rule(), plain("Display Settings\u2026", page("display")));
  },
};

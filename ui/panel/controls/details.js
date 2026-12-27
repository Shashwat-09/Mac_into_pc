// What opens in place of the pieces: a glass sheet with a head, a switch and rows, one for Wi-Fi, one for Bluetooth, one for the display.
// Sound has more to do and is a view of its own (../sound.js) in the same clothes.
import { does, el, ic, KEEP, quiet, setText } from "../parts.js";
import { glyph } from "../../icons.js";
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
  wifi(d, back) {
    const name = el("span", { class: "cut" }), sign = ic("wifi"), now = el("div", { class: "row more-row still" }, el("span", { class: "round s on" }, sign), name);
    const known = el("div", { hidden: true }, caption("Connected"), now), off = el("p", { class: "none" });
    d.watch(({ wifi: w }, on) => {
      const net = on("wifi") && w.ssid;
      known.hidden = !net; off.hidden = !!net;
      setText(name, w?.ssid ?? ""); setText(sign, glyph(w?.signal == null || w.signal > 66 ? "wifi" : w.signal > 33 ? "wifi2" : "wifi1"));
      setText(off, !w?.available ? "This PC has no Wi-Fi." : on("wifi") ? "Not connected to a network." : "Wi-Fi is off.");
      now.title = [w?.ssid, w?.signal != null && `Signal ${w.signal}%`].filter(Boolean).join("\n"); // the whole name: a long one is cut
    });
    return sheet("Wi-Fi", head("Wi-Fi", back, toggle(d, "wifi", "Wi-Fi")), known, off, rule(),
      plain("Other Networks\u2026", does("The list of networks could not open.", "launch", { target: "ms-availablenetworks:" })), plain("Wi-Fi Settings\u2026", page("network-wifi")));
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

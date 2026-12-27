// Aurora: light and airy. Capsules, two thick bars, round switches with their names, rings.
import { el, ic, setText, tabs } from "../parts.js";

export default function aurora(ctx, d) {
  const net = (name, label) => d.flip(name, el("button", { class: "tile group" }, el("span", { class: "round" }, ic(name)), el("span", { class: "words" }, el("b", { class: "cut" }, label), d.state(name))));
  const dial = (icon, name, label, onclick) => el("button", { class: "dial", "aria-label": label, title: label, ...(onclick && { onclick }) }, el("span", { class: "round" }, ic(icon)), name);
  // The sign at the end of the bar is painted by the bar; the button over it only takes the click.
  const thick = (name, label, onclick) => d.only(name, el("div", { class: "thick" }, d.slide(name), el("button", { class: "over", "aria-label": label, title: label, onclick })));
  const ring = (name, label) => {
    const r = el("span", { class: "ring" }), node = el("div", { class: "dial" }, r, label);
    d.gauge(name, (v, more) => { r.style.setProperty("--v", v); setText(r, v + "%"); node.title = more; });
    return node;
  };
  const m = d.media();
  return el("div", { class: "col" }, tabs(ctx, "control"),
    el("div", { class: "two" }, net("wifi", "Wi-Fi"), net("bluetooth", "Bluetooth")),
    thick("volume", "Sound Outputs and App Volumes", d.sound), thick("brightness", "Display Settings", d.windows("display")),
    el("div", { class: "dials" }, d.flip("muted", dial("mute", "Mute", "Mute")), d.flip("dark", dial("darkmode", "Dark", "Dark Mode")), d.flip("awake", dial("cup", "Awake", "Keep Awake")),
      dial("crop", "Capture", "Capture the Screen", d.shot), dial("lock", "Lock", "Lock Screen", d.lock), d.dnd(dial("focus", el("span", { class: "says" }, "Do Not Disturb", " ", d.state("dnd")), "Do Not Disturb"))),
    d.only("media", el("section", { class: "group media", "aria-label": "Now Playing" }, m.cover, el("div", { class: "words" }, m.song, m.artist), m.prev, m.play, m.next)),
    el("div", { class: "rings" }, ring("cpu", "Processor"), ring("memory", "Memory"), d.only("battery", ring("battery", "Battery"))));
}

// Horizon: one cool blue sheet of rows. Rulers for the values, dots for the figures.
import { button, el, ic, setText, tabs } from "../parts.js";

export default function horizon(ctx, d) {
  const net = (name, label) => d.flip(name, el("button", { class: "row net" }, el("span", { class: "round" }, ic(name)), el("span", { class: "words" }, el("b", { class: "cut" }, label), d.state(name)), el("span", { class: "switch", "aria-hidden": "true" })));
  const quick = (icon, label, last) => el("button", { class: "row quick" }, el("span", { class: "round s" }, ic(icon)), el("span", { class: "cut" }, label), last);
  const flip = (name, icon, label) => d.flip(name, quick(icon, label, d.state(name)));
  const go = (icon, label, run) => { const b = quick(icon, label, ic("right")); b.addEventListener("click", run); return b; };
  const figure = (name, label) => {
    const n = el("b", { class: "num" }), dots = Array.from({ length: 10 }, () => el("i")), node = el("div", { class: "group figure" }, el("span", { class: "cap" }, label), n, el("span", { class: "dots", "aria-hidden": "true" }, ...dots));
    d.gauge(name, (v, more) => { setText(n, v + "%"); node.title = more; dots.forEach((x, i) => x.classList.toggle("lit", i < Math.round(v / 10))); });
    return node;
  };
  const m = d.media();
  return el("div", { class: "col" }, tabs(ctx, "control"),
    el("div", { class: "group" }, net("wifi", "Wi-Fi"), net("bluetooth", "Bluetooth")),
    el("div", { class: "group rulers" }, d.only("volume", el("div", { class: "line" }, d.slide("volume"), button("right", "Sound Outputs and App Volumes", d.sound))),
      d.only("brightness", el("div", { class: "line" }, d.slide("brightness"), button("right", "Display Settings", d.windows("display"))))),
    el("div", { class: "group quicks" }, flip("muted", "mute", "Mute"), go("crop", "Screenshot", d.shot), flip("dark", "darkmode", "Dark Mode"), go("lock", "Lock Screen", d.lock), flip("awake", "cup", "Keep Awake"), d.dnd(quick("focus", "Do Not Disturb", d.state("dnd")))),
    d.only("media", el("section", { class: "group media", "aria-label": "Now Playing" }, m.cover, el("div", { class: "words" }, m.song, m.artist), m.prev, m.play, m.next, m.progress)),
    el("div", { class: "figures" }, figure("cpu", "Processor"), figure("memory", "Memory"), d.only("battery", figure("battery", "Battery"))));
}

// Deck: big things to hit. Two tiles, tall bars beside them, a strip of switches, one line of figures.
import { button, el, ic, setText } from "../parts.js";

export default function deck(ctx, d) {
  const net = (name, label) => d.flip(name, el("button", { class: "tile group" }, el("span", { class: "round" }, ic(name)), el("span", { class: "words" }, el("b", { class: "cut" }, label), d.state(name))));
  const calm = d.dnd(el("button", { class: "tile group" }, el("span", { class: "round" }, ic("focus")), el("span", { class: "words" }, el("b", { class: "two-lines" }, "Do Not Disturb"), " ", d.state("dnd"))));
  const key = (icon, label, onclick) => el("button", { class: "round", "aria-label": label, title: label, ...(onclick && { onclick }) }, ic(icon));
  const figure = (name, label) => { const n = el("span", { class: "num" }); d.gauge(name, (v, more) => { setText(n, `${label} ${v}%`); n.title = more; }); return n; };
  const m = d.media(), w = d.sky(), date = new Date().toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
  return el("div", { class: "col" },
    el("header", { class: "fresh" }, el("button", { class: "way", title: "Today", onclick: () => ctx.go("today") }, date), el("button", { class: "way", title: "Weather", onclick: () => ctx.go("weather") }, w.icon, w.temp)),
    el("div", { class: "decks" }, el("div", { class: "stack" }, net("wifi", "Wi-Fi"), net("bluetooth", "Bluetooth"), calm), d.only("volume", d.slide("volume")), d.only("brightness", d.slide("brightness"))),
    el("div", { class: "group strip dials" }, d.flip("muted", key("mute", "Mute")), d.flip("dark", key("darkmode", "Dark Mode")), d.flip("awake", key("cup", "Keep Awake")), key("crop", "Screenshot", d.shot), key("lock", "Lock Screen", d.lock), key("speaker", "Sound Outputs and App Volumes", d.sound)),
    d.only("media", el("section", { class: "group media", "aria-label": "Now Playing" }, m.cover, el("div", { class: "words" }, m.song, m.artist, m.progress), m.prev, m.play, m.next)),
    el("footer", { class: "facts" }, el("p", { class: "cap cut" }, figure("cpu", "CPU"), figure("memory", "Memory"), d.only("battery", figure("battery", "Battery"))), button("bell", "Notifications", d.notes), button("settings", "Mac_into_pc Settings", d.settings)));
}

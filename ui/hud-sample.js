// Sample answers for a browser. ?level=40, ?muted, ?none: no output, ?long: a long name, ?kind=brightness, ?broken: the level cannot be set.
import { emitMock, samples } from "./bridge.js";
import { mockGlass } from "./popup.js";

const P = new URLSearchParams(location.search), kind = P.get("kind") ?? "volume";
const names = { volume: P.has("long") ? "Headphones (WH-1000XM4 Hands-Free AG Audio, second pair)" : "Speakers (Realtek Audio)", brightness: "Built-in Display" };
let h = { v: 1, kind, level: +(P.get("level") ?? 40), muted: P.has("muted"), device: P.has("none") ? "" : names[kind], glass: null }, open = true;

samples.hud_state = async () => { h.glass ??= await mockGlass(document.getElementById("sheet")); return open ? { ...h } : null; };
samples.set_control = (a) => {
  (window.__sent ??= []).push(a);
  if (P.has("broken")) return Promise.reject("No sound output was found.");
  h.level = a.value;
  return null;
};
/** What the app would say, for trying it here. */
window.sample = {
  news(change) { open = true; h = { ...h, ...change, v: h.v + 1 }; emitMock("hud-changed", { ...h }); },
  go() { open = false; emitMock("hud-changed", null); },
};

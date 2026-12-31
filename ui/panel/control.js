// Controls. The values and what may go wrong with them are here, once; how it looks is in controls/, one file for each style.
import { act, bar, close, clothes, degrees, does, el, hush, ic, invoke, KEEP, openNotes, openSettings, quiet, say, setName, setText, slider, top, why } from "./parts.js";
import { live } from "../bridge.js";
import { glyph } from "../icons.js";
import { weatherIcon, weatherName } from "../weather-icons.js";
import mac from "./controls/mac.js";
import horizon from "./controls/horizon.js";
import aurora from "./controls/aurora.js";
import deck from "./controls/deck.js";

if (!live) await import("./controls/sample.js");
const LAYOUTS = { mac, horizon, aurora, deck };
const HOLD_MS = 1000, AGREE_MS = 5000, ECHO_MS = 250, LONG_MS = 500;
const held = new Map(); // control name -> { value, timer }: what the user just chose wins over status events for a while
const shown = (name, value) => held.has(name) ? held.get(name).value : value;
const SAID = { wifi: "Wi-Fi", bluetooth: "Bluetooth", dark: "Dark mode", awake: "Keep awake", dock: "The Dock", muted: "Mute", volume: "Volume", brightness: "Brightness", dnd: "Do Not Disturb" };
/** Do Not Disturb as Windows has it, null while nobody knows. It is no part of the status: it has its own command and its own event. */
let dnd = null;

// Wi-Fi and Bluetooth say Ok while the change still goes on, and the player answers from an old copy:
// these hold until a status agrees (not one that comes with the command's own echo), at most 5 s; then the status wins.
const AGREE = { wifi: (s) => s.wifi?.on, bluetooth: (s) => s.bluetooth?.on, media: (s) => s.media?.playing, dnd: () => dnd };
const READ = { wifi: (s) => s.wifi?.on, bluetooth: (s) => s.bluetooth?.on, muted: (s) => s.volume?.muted, dark: (s) => s.dark_mode, awake: (s) => s.keep_awake, dock: (_, set) => set?.dock_hide === "always", dnd: () => dnd };
/** Does this machine have it? What is not listed is always there. */
const THERE = { wifi: (s) => s.wifi?.available, bluetooth: (s) => s.bluetooth?.available, muted: (s) => s.volume, volume: (s) => s.volume, brightness: (s) => s.brightness != null, media: (s) => s.media, battery: (s) => s.battery, dnd: () => dnd !== null };
let dockWas = "maximized"; // when the Dock hides by itself: back to this when it is shown again
const there = (name, s) => !(name in THERE) || !!THERE[name](s);

const readDnd = async () => { const v = await quiet("dnd_get"); dnd = v === KEEP ? null : v; };

export default async function control(ctx) {
  const [status] = await Promise.all([quiet("status"), readDnd()]);
  let last = status, set = ctx.settings;
  if (last === KEEP) last = null;
  if (!last) return { node: el("div", { class: "col" }, ...(ctx.style === "mac" ? [] : [top(ctx, "control", "Controls")]), el("p", { class: "none cell" }, "Controls are not available right now.")), ...clothes(ctx), events: { "status-changed": () => ctx.again() } };

  const refresh = async () => { const [s] = await Promise.all([quiet("status"), readDnd()]); if (s !== KEEP) update(s); };
  function hold(name, value, ms = name in AGREE ? AGREE_MS : HOLD_MS) {
    clearTimeout(held.get(name)?.timer);
    const h = { value, calm: Infinity, timer: ms ? setTimeout(() => { if (held.get(name) === h) held.delete(name); refresh(); }, ms) : 0 };
    held.set(name, h);
  }
  const release = (name) => { clearTimeout(held.get(name)?.timer); held.delete(name); };
  async function send(anchor, name, value, dragging = false) {
    const h = held.get(name), key = "set_control:" + name;
    try {
      await (name === "dock" ? hideDock(value) : name === "dnd" ? invoke("dnd_set", { on: value }).then((v) => { dnd = v; }) : invoke("set_control", { name, value }));
      hush(key);
      if (h && held.get(name) === h) h.calm = performance.now() + ECHO_MS; // statuses until now are the echo
    } catch (e) {
      if (dragging) return; // keep the slider under the mouse; the end of the drag tries once more and decides
      release(name); refresh();
      say(anchor, why(e, name === "dnd" ? "Windows did not switch Do Not Disturb." : name === "media" ? "The player did not respond." : `${SAID[name]} did not change.`), key);
    }
  }

  function hideDock(hide) {
    if (hide && set?.dock_hide !== "always") dockWas = set?.dock_hide ?? dockWas;
    return invoke("set_settings", { patch: { dock_hide: hide ? "always" : dockWas } });
  }

  // ---------- what a layout is built from. Each of these keeps itself up to date. ----------
  const switches = [], states = [], onlys = [], gauges = [], watchers = [], bars = { volume: [], brightness: [] };
  let media = null, sky = null, built = false;
  /** What is made after the first picture (a sheet with more, a piece from the gallery) is painted at once. */
  let soon = false;
  const fresh = () => { if (built && !soon) { soon = true; queueMicrotask(() => { soon = false; update(last); }); } };
  const desk = {
    /** Makes a button the switch for `name`. */
    flip(name, node) {
      node.setAttribute("role", "switch"); node.setAttribute("aria-checked", "false");
      node.addEventListener("click", () => { const v = node.getAttribute("aria-checked") !== "true"; hold(name, v); update(last); send(node, name, v); });
      switches.push([name, node]); fresh();
      return node;
    },
    /** Makes a button the switch for Do Not Disturb. Held down, or with the right button, it opens what Windows has for it. */
    dnd(node) {
      const more = () => desk.windows("notifications")({ currentTarget: node });
      let timer = 0, held = false;
      const stop = () => { clearTimeout(timer); timer = 0; };
      node.classList.add("dnd");
      node.addEventListener("pointerdown", (e) => { stop(); held = false; if (e.button === 0) timer = setTimeout(() => { held = true; more(); }, LONG_MS); });
      for (const t of ["pointerup", "pointerleave", "pointercancel"]) node.addEventListener(t, stop);
      node.addEventListener("click", (e) => { if (held && e.detail) e.stopImmediatePropagation(); held = false; }); // before the switch: the end of a long press
      node.addEventListener("contextmenu", (e) => { e.preventDefault(); more(); });
      return desk.flip("dnd", node);
    },
    /** Its state in words: the network, "On" or "Off". */
    state(name) { const n = el("span", { class: "cut" }); states.push([name, n]); fresh(); return n; },
    /** Volume or brightness in the look of the style. */
    slide(name) {
      const loud = name === "volume", change = (v, dragging) => { hold(name, v, dragging ? 0 : HOLD_MS); send(one.node, name, v, dragging); };
      const one = slider({ label: loud ? "Volume" : "Brightness", ...(loud ? bar(ctx, "volume0", "volume2", "volume") : bar(ctx, "sunlow", "sun", "sun")), change });
      bars[name].push(one); fresh();
      return one.node;
    },
    /** A node that is there only while the machine has this. */
    only(name, node) { onlys.push([name, node]); return node; },
    /** What is playing: the parts, for the layout to place. */
    media() {
      const key = (icon, label, value) => el("button", { class: "round s bare", "aria-label": label, title: label, onclick: (e) => send(e.currentTarget, "media", value) }, ic(icon));
      const play = el("button", { class: "round s", onclick: () => { const v = !shown("media", last.media?.playing); hold("media", v); update(last); send(play, "media", "playpause"); } }, ic("play")), fill = el("i");
      return media = { cover: el("div", { class: "cover" }), song: el("b", { class: "cut" }), artist: el("span", { class: "cut" }), prev: key("prev", "Previous Track", "prev"), play, next: key("next", "Next Track", "next"), fill, progress: el("div", { class: "progress" }, fill) };
    },
    /** paint(percent, more) for "cpu", "memory" or "battery"; more: "9.8 of 15.6 GB", "2 h 51 min left". */
    gauge(name, paint) { gauges.push([name, paint]); fresh(); },
    /** For a still picture of the battery piece. */
    charge: () => last.battery ?? { percent: 100, charging: false },
    /** Does this PC have what a piece needs ("brightness", "volume", "battery")? */
    has: (need) => !need || there(need, last),
    /** fn(status, on) now and with every news; on("wifi") is what the switch shows. */
    watch(fn) { watchers.push(fn); fresh(); },
    go: (view) => ctx.go(view),
    /** Light or dark as in the settings: what lies beside the clear glass follows them, the glass does not. */
    theme: () => set?.theme && set.theme !== "auto" ? set.theme : ctx.dark() ? "dark" : "light",
    /** The weather in two words, for the way to its page. */
    sky() { if (built) quiet("weather_now").then(showSky); return sky = { icon: el("span", { class: "wx-place" }, ic("cloud")), temp: el("b", { class: "cut" }, "Weather"), name: el("span", { class: "cut" }) }; },
    windows: (page) => does("Windows settings could not open.", "launch", { target: "ms-settings:" + page }),
    shot: does("The screenshot did not start.", "shot_begin", { mode: "bar", copy: false }),
    lock: async (e) => { if (await act(e.currentTarget, "Windows did not lock.", "set_control", { name: "power", value: "lock" })) close(); },
    settings: openSettings, notes: openNotes, sound: () => ctx.go("sound"),
  };
  const made = (LAYOUTS[ctx.style] ?? mac)(ctx, desk), node = made.node ?? made;

  let art, run;
  function showMedia(m) {
    if (!media) return;
    run?.cancel(); run = null;
    setName(media.song, m ? m.title || m.app : "Not Playing"); setName(media.artist, m?.artist ?? "");
    media.artist.hidden = !m?.artist;
    for (const b of [media.prev, media.play, media.next]) b.disabled = !m;
    if (art !== (m?.art ?? null)) { art = m?.art ?? null; media.cover.replaceChildren(art?.startsWith("data:image/") ? el("img", { src: art, alt: "", draggable: "false" }) : ic("music")); }
    const playing = !!m && shown("media", m.playing);
    setText(media.play.firstChild, glyph(playing ? "pause" : "play"));
    media.play.setAttribute("aria-label", playing ? "Pause" : "Play");
    media.progress.hidden = !m?.duration_s;
    if (!m?.duration_s) return;
    const done = Math.min(1, m.position_s / m.duration_s);
    media.fill.style.transform = `scaleX(${done})`;
    // Between two status events the line runs on by itself, at the speed of the song.
    if (playing && done < 1 && node.contains(media.progress) && !matchMedia("(prefers-reduced-motion: reduce)").matches) run = media.fill.animate({ transform: [`scaleX(${done})`, "scaleX(1)"] }, { duration: (m.duration_s - m.position_s) * 1000, fill: "forwards" });
  }
  function showSky(w) {
    if (!sky || w === KEEP) return;
    sky.icon.replaceChildren(w ? weatherIcon(w.code, w.day, 20) : ic("cloud"));
    setText(sky.temp, w ? degrees(ctx, w.temp) : "Weather"); setText(sky.name, w ? weatherName(w.code, w.day) : "Choose a city");
  }

  function update(s) {
    last = s;
    for (const [name, read] of Object.entries(AGREE)) { const h = held.get(name); if (h && performance.now() > h.calm && read(s) === h.value) release(name); }
    const on = (name) => there(name, s) && !!shown(name, READ[name](s, set));
    for (const [name, n] of switches) {
      n.setAttribute("aria-checked", String(on(name))); n.disabled = !there(name, s);
      n.querySelector(".switch")?.setAttribute("aria-checked", String(on(name)));
    }
    for (const [name, n] of states) {
      const net = name === "wifi" && on(name) && (s.wifi.ssid || (s.wifi.signal == null && (s.ethernet ? "Ethernet" : "Not Connected")));
      setText(n, !there(name, s) ? "Not available" : !on(name) ? "Off" : net || "On");
      if (net) n.title = net; else n.removeAttribute("title"); // a long one is cut
    }
    for (const [name, n] of onlys) n.hidden = !there(name, s);
    if (s.brightness != null) for (const v of bars.brightness) if (!v.dragging) v.set(shown("brightness", s.brightness));
    if (s.volume) for (const v of bars.volume) {
      const muted = on("muted");
      if (!v.dragging) v.set(shown("volume", s.volume.level));
      v.icon(muted ? "mute" : v.low); v.node.classList.toggle("off", muted); v.node.title = s.volume.device;
    }
    showMedia(s.media);
    const h = s.hardware ?? {}, b = s.battery;
    const now = { cpu: [h.cpu ?? 0, ""], memory: [h.mem_percent ?? 0, h.mem_total_gb ? `${h.mem_used_gb.toFixed(1)} of ${h.mem_total_gb.toFixed(1)} GB` : ""], battery: [b?.percent ?? 0, b?.charging ? "Charging" : b?.minutes_left ? timeLeft(b.minutes_left) : ""] };
    for (const [name, paint] of gauges) paint(...now[name], b);
    for (const fn of watchers) fn(s, on);
    made.update?.(s);
  }
  update(last); built = true;
  if (sky) quiet("weather_now").then(showSky);
  return {
    node, ...clothes(ctx), keys: made.keys, outside: made.outside,
    events: { "status-changed": update, "dnd-changed": (v) => { dnd = v; update(last); }, "weather-changed": showSky, "settings-changed": (s) => {
      const degreesNow = s.fahrenheit !== set?.fahrenheit;
      set = s; update(last); made.settings?.(s);
      if (degreesNow) { ctx.settings = s; quiet("weather_now").then(showSky); }
    } },
    stop: () => { made.stop?.(); run?.cancel(); for (const h of held.values()) clearTimeout(h.timer); held.clear(); },
  };
}
function timeLeft(min) { const h = Math.floor(min / 60), m = min % 60; return [h && `${h} h`, m && `${m} min`].filter(Boolean).join(" ") + " left"; }

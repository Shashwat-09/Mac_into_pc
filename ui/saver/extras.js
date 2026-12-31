// The lock screen shows more than the clock: who it waits for, what it waits for, messages, what plays, battery and Wi-Fi.
import { call, on, noteIconUrl } from "../bridge.js";
import { glyph, paint } from "../icons.js";

const $ = (id) => document.getElementById(id), calm = matchMedia("(prefers-reduced-motion: reduce)");
const set = (id, text) => { if ($(id).textContent !== text) $(id).textContent = text; };
const show = (id, on) => { $(id).hidden = !on; };
paint();

/** What the line at the bottom says, or the capsule. */
function words(s) {
  if (s.mode !== "lock") return [s.locks ? "Press a key to sign in" : "Move the mouse or press a key"];
  if (s.ask === "asking") return ["", "Use Windows Hello or your PIN"];
  if (s.ask === "refused") return ["", "Not signed in. Press a key to try again"];
  if (s.stuck) return [s.hello === false ? "Windows did not confirm its lock. Press Ctrl + Alt + Del to sign out." : "Press a key for Windows Hello, or Ctrl + Alt + Del to sign out."];
  if (s.ask === "locking") return ["Opening Windows Sign-In…"];
  return ["Press a key to sign in"];
}

const part = (tag, props, ...inside) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...inside); return n; };
let drawn = "";
/** The sign of the menu bar: a full shape, bright as far as it is charged, with a bolt cut into it on the mains. */
function charge(percent, mains) {
  if (drawn === (drawn = `${percent} ${!!mains}`)) return;
  const body = (more) => part("rect", { y: .5, width: 23, height: 12, rx: 3.9, ...more }), bolt = "M13.1 -.4 6.9 7.3h3.9l-1.1 6.1 6.4-7.8h-4Z";   // it stands out a little above and below
  const holes = part("mask", { id: "bolt", maskUnits: "userSpaceOnUse", x: 0, y: 0, width: 26, height: 13 }, part("path", { d: "M0 0h26v13H0Z", fill: "#fff" }));
  if (mains) holes.append(part("path", { d: bolt, fill: "#000", stroke: "#000", "stroke-width": 2.2, "stroke-linejoin": "round" }));
  const full = part("clipPath", { id: "full" }, part("rect", { width: Math.max(2.5, 23 * Math.min(100, percent) / 100), height: 13 }));
  $("charge").replaceChildren(part("svg", { viewBox: "0 0 26 13", width: 26, height: 13, fill: "currentColor" }, holes, full,
    part("g", { mask: "url(#bolt)" }, body({ opacity: .42 }), part("path", { d: "M24.2 4.5c1 .3 1.5 1 1.5 2s-.5 1.7-1.5 2Z", opacity: .5 }), body({ "clip-path": "url(#full)" })),
    ...(mains ? [part("path", { d: bolt })] : [])));
}

let face = "", asked = "";
export function facts(s, numbers) {
  const lock = s.mode === "lock", name = (s.name || "").trim(), [line, capsule] = words(s);
  if (face !== `${name} ${s.picture ?? ""}`) {
    face = `${name} ${s.picture ?? ""}`;
    const letter = () => $("who").replaceChildren([...name][0]?.toLocaleUpperCase() ?? "");
    letter();
    if (s.picture?.startsWith("data:image/")) { const i = new Image(); i.alt = ""; i.onload = () => { if (face.endsWith(s.picture)) $("who").replaceChildren(i); }; i.src = s.picture; }
  }
  show("who", !!(name || s.picture)); show("name", !!name); set("name", name);
  set("hint", line); show("hint", !!line);
  set("words", capsule ?? ""); show("capsule", !!capsule);
  // While Windows opens its sign-in the button is gone but keeps its room, or everything above would jump down.
  show("signin", lock && s.here); $("signin").classList.toggle("gone", s.ask === "locking");
  show("safe", lock && s.safe);
  if (s.ask === "refused" && asked !== "refused" && !calm.matches) $("capsule").animate({ translate: ["0", "-9px", "8px", "-6px", "4px", "0"] }, { duration: 380, easing: "ease-in-out" });
  asked = s.ask;
  const b = s.battery;
  show("battery", b != null);
  if (b != null) {
    set("level", `${Math.round(b)}%`); show("level", !lock || !!numbers);
    charge(b, s.charging);
    $("battery").setAttribute("aria-label", `Battery ${Math.round(b)}%${s.charging ? ", charging" : ""}`);
  }
  if (lock) { notes(s.notes ?? []); follow(s.music); } else { show("notes", false); show("music", false); show("wifi", false); }
}

let seen = "";
function notes(list) {
  list = list.filter((n) => n?.app && n.count > 0).slice(0, 3);
  if (seen !== JSON.stringify(list)) {
    seen = JSON.stringify(list);
    $("notes").replaceChildren(...list.map(({ app, app_id, count }) => {
      const li = document.createElement("li"), i = new Image(), t = document.createElement("span");
      i.alt = ""; i.onerror = () => i.remove(); i.src = noteIconUrl(app_id || app);
      t.textContent = `${count > 99 ? "99+" : count} ${count === 1 ? "message" : "messages"} from ${app}`;
      li.append(i, t); return li;
    }));
  }
  show("notes", !!list.length); align();
}
/** Every capsule is as wide as its words and stands in the middle, so its icon would mostly stand between two pixels. */
export function align() {
  const k = devicePixelRatio, h = document.querySelector("header"), a = h.getBoundingClientRect(), top = parseFloat(getComputedStyle(h).top) || 0;   // without the drift against burn-in
  for (const li of $("notes").children) {
    const i = li.querySelector("img"); li.style.translate = "none";
    if (!i || !a.width) continue;
    const r = i.getBoundingClientRect(), off = (v) => Math.round(v * k) / k - v;
    li.style.translate = `${off(r.left - a.left)}px ${off(r.top - a.top + top)}px`;
  }
}

// ---------- what plays, and Wi-Fi
let wanted = false, follows = false, last = null, art = null, hold = null, failed = 0;
function follow(music) {
  const was = wanted; wanted = music;
  if (!follows) {
    follows = true;
    on("status-changed", status);
    call("status").then((v) => { if (!last) status(v); }).catch((e) => console.warn("status", e));
  } else if (was !== wanted && last) status(last);
}
function status(v) {
  if (!v) return;
  last = v;
  const w = v.wifi, m = wanted ? v.media : null, n = w?.signal ?? 100;
  show("wifi", !!w?.available || !!v.ethernet);
  if (v.ethernet) { set("wifi", glyph("ethernet")); $("wifi").setAttribute("aria-label", "Ethernet connected"); }
  else if (w?.available) { set("wifi", glyph(!w.on ? "wifioff" : n < 25 ? "wifi1" : n < 50 ? "wifi2" : n < 75 ? "wifi3" : "wifi")); $("wifi").setAttribute("aria-label", w.on ? "Wi-Fi on" : "Wi-Fi off"); }
  show("music", !!(m?.title || m?.app));
  if ($("music").hidden) return;
  set("song", m.title || m.app); if (!failed) set("artist", m.artist || (m.title ? m.app : "") || "");
  if (art !== (m.art ?? "")) {
    art = m.art ?? "";
    const sign = document.createElement("i"); sign.className = "ic"; sign.textContent = glyph("music"); $("cover").replaceChildren(sign);
    if (art.startsWith("data:image/")) { const i = new Image(), mine = art; i.alt = ""; i.onload = () => { if (mine === art) $("cover").replaceChildren(i); }; i.src = art; }
  }
  if (hold && (hold.playing === m.playing || performance.now() > hold.until)) hold = null;
  const playing = hold ? hold.playing : m.playing;
  set("play", glyph(playing ? "pause" : "play")); $("play").setAttribute("aria-label", playing ? "Pause" : "Play");
}
for (const [id, value] of [["prev", "prev"], ["play", "playpause"], ["next", "next"]]) $(id).addEventListener("click", async () => {
  // The sign turns at once; the player says a moment later what it did.
  if (value === "playpause" && last?.media) { hold = { playing: !(hold ? hold.playing : last.media.playing), until: performance.now() + 1500 }; status(last); setTimeout(() => status(last), 1600); }
  try { await call("set_control", { name: "media", value }); }
  catch (e) {
    console.warn("media", e); hold = null; set("artist", "The player did not respond.");
    clearTimeout(failed); failed = setTimeout(() => { failed = 0; status(last); }, 3000); status(last);
  }
});

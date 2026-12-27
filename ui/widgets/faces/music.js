// Now Playing: the song of whichever player Windows knows, with its cover.
import { el, ic, setText } from "../kit.js";
import { glyph } from "../../icons.js";
import { calm, drawing, hash, lay } from "./photos.js";

/** How long a pressed button is believed while the player still tells the old state. */
const TRUST = 4000;
const NIGHT = () => drawing(400, 400, `<defs><linearGradient id="n" x2="0" y2="1"><stop stop-color="#141a44"/><stop offset=".55" stop-color="#6a3a86"/><stop offset=".72" stop-color="#f08a6c"/></linearGradient></defs><path fill="url(#n)" d="M0 0h400v400H0z"/>
<circle cx="112" cy="104" r="34" fill="#ffeccb"/><circle cx="127" cy="94" r="30" fill="#2c2459"/><path fill="#fff" d="M42 60h4v4h-4zM268 118h3v3h-3zM196 52h4v4h-4zM340 176h3v3h-3zM66 176h3v3h-3zM232 150h3v3h-3zM36 126h3v3h-3z"/>
<path fill="#32224f" d="M0 276l54-26 40 14 62-44 58 40 44-20 70 34 72-28v60H0z"/><path fill="#16122c" d="M0 286h400v114H0z"/><path fill="#2b2547" d="M196 286h8l126 114H70z"/><path fill="#ffd27a" d="M199 292h2l2 14h-6zM197 316h6l3 22h-12zM193 350h14l6 50h-26z"/>
<path fill="#ff5d5d" d="M170 302h8v5h-8zM184 302h8v5h-8z"/><path fill="#0e0b1f" d="M166 296l5-10h20l5 10v14h-30z"/><path fill="#ff6a5e" d="M168 299h7v4h-7zM187 299h7v4h-7z"/>`);
const SAMPLE = () => ({ title: "Night Drive", artist: "The Long Weekend", app: "", playing: true, position_s: 82, duration_s: 205, art: NIGHT() });
const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
const name = (n, s) => { setText(n, s); if (n.title !== s) n.title = s; };

export const music = {
  kind: "music", name: "Now Playing", says: "What is playing, with its cover.", sizes: ["s", "m"],
  make(ctx) {
    const small = ctx.size === "s", key = (sign, label, go) => el("button", { class: "wl-key", "aria-label": label, title: label, onclick: go }, ic(sign));
    const art = el("div", { class: "wl-art", "aria-hidden": "true" }), back = el("div", { class: "wl-back", "aria-hidden": "true" }), title = el("b", { dir: "auto" }), artist = el("span", { class: "wl-small", dir: "auto" });
    const play = key("play", "Play", toggle), fill = el("i"), time = el("div", { class: "wl-time", role: "img" }, fill), sign = play.firstChild; play.classList.add("wl-play");
    const on = small ? el("div", { class: "wl-song" }, art, el("div", { class: "wl-shade" }), play, title, artist)
      : el("div", { class: "wl-song" }, back, art, el("div", { class: "wl-text" }, title, artist), time, el("div", { class: "wl-keys" }, key("prev", "Previous Track", () => skip("prev")), play, key("next", "Next Track", () => skip("next"))));
    const none = el("div", { class: "wl-none" }, ic("music"), el("b", {}, "Not Playing"));

    let now = null, song = null, base = 0, at = 0, wish = null, jump = null, turn = 0, cover = null, covers = 0, over = false;
    const playing = () => !!now && (wish ? wish.v : now.playing);
    /** The place in the song by our own count, in seconds. */
    const pos = () => Math.min(now.duration_s || Infinity, base + (playing() ? Math.max(0, Date.now() - at) / 1000 : 0));
    const from = (s) => { base = s; at = Date.now(); };
    const move = () => { if (!small && now?.duration_s) fill.style.transform = `scaleX(${(pos() / now.duration_s).toFixed(4)})`; };
    function paint() {
      const yes = playing(), label = yes ? "Pause" : "Play"; setText(sign, glyph(yes ? "pause" : "play"));
      if (play.title !== label) { play.title = label; play.setAttribute("aria-label", label); }
      time.style.visibility = now.duration_s ? "" : "hidden"; if (now.duration_s) time.setAttribute("aria-label", `${clock(pos())} of ${clock(now.duration_s)}`); move();
    }
    /** A command that is shown at once. `undo` when the player did not take it; only the last one pressed decides. */
    async function press(value, show, undo) {
      if (!now) return; const n = ++turn, p = pos(), t = Date.now(), was = song; show(p); paint();
      if (await ctx.act("The player did not answer.", "set_control", { name: "media", value }) || over || n !== turn || !now || was !== song) return;
      undo(); from(p + (now.playing ? (Date.now() - t) / 1000 : 0)); paint();
    }
    function toggle() { press("playpause", (p) => { const v = !playing(); wish = { v, until: Date.now() + TRUST }; from(p); }, () => { wish = null; }); }
    function skip(value) { press(value, () => { jump = { until: Date.now() + TRUST }; from(0); }, () => { jump = null; }); }

    async function dress(m) {
      const src = typeof m.art === "string" && m.art.startsWith("data:image/") ? m.art : null, id = src ?? "none " + m.title + m.artist; if (id === cover) return; cover = id;
      const my = ++covers; let img = null;
      if (src) { img = el("img", { src, alt: "", draggable: "false" }); const ok = await img.decode().then(() => true, () => false); if (over || my !== covers) return; if (!ok) img = null; }
      // Without a cover: two colours made from the name, always the same for a song.
      const plain = () => el("div", { class: "wl-ground", style: `--h:${hash(m.title + m.artist) % 360}` }, ic("music"));
      lay(art, img ?? plain()); if (!small) lay(back, img ? img.cloneNode() : plain());
    }
    function update(m) {
      on.hidden = !m; none.hidden = !!m;
      if (!m) { now = song = wish = jump = cover = null; covers++; for (const b of [art, back]) { calm(b); b.replaceChildren(); } return; }
      const id = JSON.stringify([m.title, m.artist, m.app]), fresh = id !== song, mine = fresh ? -1 : pos(), t = Date.now(), p = m.position_s || 0;
      if (fresh || jump && t > jump.until) jump = null;
      if (wish && (fresh || m.playing === wish.v || t > wish.until)) wish = null;
      // Whole seconds are told: our own count goes on while it agrees, so the line never jumps back.
      now = m; song = id; if (!jump) from(mine >= p && mine <= p + 1 ? mine : p); else from(mine);
      name(title, m.title || m.app || "Unknown Title"); name(artist, m.artist || ""); artist.hidden = !m.artist; dress(m); paint();
    }
    if (ctx.preview) update(SAMPLE());
    else { ctx.on("status", (s) => update(s?.media ?? null)); if (!small) ctx.every("second", () => { if (playing()) move(); }); }
    return { node: [on, none], stop() { over = true; covers++; turn++; calm(art); calm(back); } };
  },
};

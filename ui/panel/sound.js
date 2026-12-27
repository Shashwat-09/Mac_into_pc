// Sound: where it goes, how loud all of it is, and how loud each app is.
import { back, bar as dress, clothes, el, hush, ic, invoke, quiet, KEEP, say, setName, setText, sharpen, slider, snap, why } from "./parts.js";
import { glyph } from "../icons.js";
import { head, page, plain, rule } from "./controls/details.js";
import { iconUrl, sharp } from "../bridge.js";

const ICON = 30; // the whole picture of an app: the tile in it is 24
const HOLD_MS = 10000, NEAR_MS = 1000, EVERY_MS = 2000, READ_MS = 3000, OPEN_MS = 400;
// Windows gives the output only a name, so the picture is a guess from it.
const ON_EARS = /head(phone|set)|ear(phone|bud|piece)|buds|airpods|\bW[HF]-/i;

/** Like quiet(), but a read that Windows never answers counts as failed, so the next one can start. */
const read = (name) => new Promise((done) => {
  const late = setTimeout(done, READ_MS, KEEP);
  quiet(name).then((v) => { clearTimeout(late); done(v); });
});

/** A value that Windows owns and the user moves. What was just chosen stays until a read agrees, at most 10 s: Windows may
 *  say Ok long before it is done. When it refuses, the last good value comes back with one sentence.
 *  paint(value) shows it, busy() says "still moving". */
function shared({ paint, send, busy = () => false, failed }) {
  let good, value, turn = 0, open = false, since = 0;
  const show = (v) => { value = v; paint(v); };
  const agrees = (v, age) => v === value || (typeof v === "number" && age > NEAR_MS && Math.abs(v - value) <= 1); // some devices round
  return {
    get value() { return value; },
    get open() { return open; }, // chosen, but no read has agreed yet
    release(before = Infinity) { if (since < before) open = false; }, // stop waiting for what was chosen before that time
    seen(v) {
      const age = performance.now() - since;
      if (busy() || (open && age < HOLD_MS && !agrees(v, age))) return;
      open = false; good = v; show(v);
    },
    async choose(v, dragging = false) {
      const mine = ++turn;
      open = true; since = performance.now(); show(v);
      try { await send(v); good = v; return true; }
      catch (e) {
        if (mine !== turn || dragging || busy()) return false; // the end of the drag tries once more and decides
        open = false; if (good !== undefined) show(good);
        failed(e); return false;
      }
    },
  };
}

export default async function sound(ctx) {
  let stopped = false, timer = 0;
  // In the mac style it is the same sheet with more as that of Wi-Fi: see controls/details.js. Elsewhere each list is a field under its heading.
  const mac = ctx.style === "mac", group = mac ? "list" : "group list";
  const part = (id, title, ...kids) => el("section", { class: "part", "aria-labelledby": id }, el("h2", { class: "cap", id }, title), ...kids);

  // ---------- output ----------
  const outs = el("div", { class: group, role: "radiogroup", "aria-labelledby": "snd-out" }, el("p", { class: "none" }, "Looking for sound outputs."));
  const choices = () => [...outs.querySelectorAll('[role="radio"]')];
  const mark = (id) => {
    const all = choices(), at = Math.max(0, all.findIndex((r) => r.dataset.key === id));
    all.forEach((r, i) => { r.setAttribute("aria-checked", String(r.dataset.key === id)); r.tabIndex = i === at ? 0 : -1; });
  };
  let switched = 0; // when another output was chosen, until a read agrees
  const output = shared({
    paint: mark, send: (id) => invoke("sound_set_output", { id }),
    failed(e) {
      switched = 0;
      if (outs.contains(document.activeElement)) outs.querySelector('[tabindex="0"]')?.focus();
      say(outs, why(e, "Windows did not switch the sound output."), "sound_set_output");
    },
  });
  async function pick(row) {
    if (row.getAttribute("aria-checked") === "true" && !output.open) return;
    switched = performance.now();
    if (await output.choose(row.dataset.key)) hush("sound_set_output");
    refresh(true);
  }
  outs.addEventListener("keydown", (e) => {
    const all = choices(), i = all.indexOf(document.activeElement), n = all.length;
    const to = { ArrowDown: i + 1, ArrowRight: i + 1, ArrowUp: i - 1 + n, ArrowLeft: i - 1 + n, Home: 0, End: n - 1 }[e.key];
    if (i < 0 || to == null) return;
    e.preventDefault(); all[to % n].focus(); pick(all[to % n]);
  });
  let drawn = null;
  function showOutputs(list) {
    if (list === KEEP) { if (drawn === null) outs.replaceChildren(el("p", { class: "none" }, "Sound outputs are not available right now.")); return; }
    const print = JSON.stringify(list.map((o) => [o.id, o.name]));
    if (print !== drawn) {
      const key = outs.contains(document.activeElement) ? document.activeElement.dataset.key : null;
      drawn = print;
      outs.replaceChildren(...list.map((o) => el("button", { class: "row out", role: "radio", "aria-checked": "false", "data-key": o.id, title: o.name, onclick: (e) => pick(e.currentTarget) },
        el("span", { class: "round s" }, ic(ON_EARS.test(o.name) ? "headphones" : "speaker")), el("span", { class: "cut" }, o.name), ic("check"))));
      if (!list.length) outs.append(el("p", { class: "none" }, "No sound output is connected."));
      if (key !== null) (choices().find((r) => r.dataset.key === key) ?? choices()[0])?.focus();
      if (!list.some((o) => o.id === output.value)) output.release(); // unplugged: nothing left to wait for
      mark(output.value ?? null);
    }
    output.seen(list.find((o) => o.current)?.id ?? null);
    if (switched && !output.open) { // the other output has its own volume and its own apps
      for (const held of [master, ...rows.values()]) held.release(switched);
      switched = 0; refresh(true);
    }
  }

  // ---------- all of it ----------
  const all = slider({ label: "Volume", ...dress(ctx, "volume0", "volume2", "volume"), upright: false, end: null, change: (v, dragging) => master.choose(v, dragging).then((ok) => ok && hush("volume")) });
  const master = shared({
    paint: all.set, busy: () => all.dragging, send: (value) => invoke("set_control", { name: "volume", value }),
    failed(e) { say(all.node, why(e, "Volume did not change."), "volume"); readMaster(); },
  });
  const whole = mac ? el("section", { class: "part", "aria-label": "Volume" }, all.node, rule()) : part("snd-all", "Volume", all.node);
  let heard = false; // a status came through
  function showMaster(s) {
    if (s === KEEP) return;
    heard = true;
    whole.hidden = !s?.volume;
    if (!s?.volume) return;
    master.seen(s.volume.level);
    all.icon(s.volume.muted ? "mute" : all.low);
    all.node.classList.toggle("off", s.volume.muted);
    all.node.title = s.volume.muted ? "Sound is muted" : "";
  }
  const readMaster = async () => { const s = await read("status"); if (!stopped) showMaster(s); };

  // ---------- apps ----------
  const none = el("p", { class: "none" }, "Looking for apps with sound."), list = el("div", { class: group }, none), rows = new Map();
  function appRow({ id, exe }) {
    const key = "sound_set_app:" + id, set = (level, muted) => invoke("sound_set_app", { id, level, muted });
    const failed = (e) => { say(node, why(e, "The volume of this app did not change."), key); refresh(); };
    const calm = (ok) => ok && hush(key);
    const icon = exe ? el("img", { src: iconUrl(exe, sharp(ICON)), style: `width:${snap(ICON)}px;height:${snap(ICON)}px`, alt: "", draggable: "false", onerror: () => icon.replaceWith(ic("music")) }) : ic("bell");
    const name = el("span", { class: "cut" }), number = el("span", { class: "num cap" });
    const bar = slider({ label: "", thin: true, change: (v, dragging) => level.choose(v, dragging).then(calm) });
    const mute = el("button", { class: "round s", "aria-pressed": "false", "data-key": "mute:" + id, onclick: () => muted.choose(mute.getAttribute("aria-pressed") !== "true").then(calm) }, ic("volume"));
    const level = shared({ paint: (v) => { bar.set(v); setText(number, v + "%"); }, busy: () => bar.dragging, send: (v) => set(v, null), failed });
    const muted = shared({
      paint(on) {
        mute.setAttribute("aria-pressed", String(on)); mute.classList.toggle("on", on);
        setText(mute.firstChild, glyph(on ? "mute" : "volume")); bar.node.classList.toggle("off", on);
      },
      send: (on) => set(null, on), failed,
    });
    const node = el("div", { class: "row app", role: "group" }, icon, el("div", { class: "mid" }, el("div", {}, name, number), bar.node), mute);
    return {
      node, get busy() { return bar.dragging; }, release(before) { level.release(before); muted.release(before); },
      seen(a) {
        setName(name, a.name); node.setAttribute("aria-label", a.name); bar.node.setAttribute("aria-label", `${a.name} volume`);
        mute.title = `Mute ${a.name}`; mute.setAttribute("aria-label", mute.title);
        level.seen(a.level); muted.seen(a.muted);
      },
    };
  }
  /** Rows keep their place while the panel is open, so nothing moves away under the mouse: new apps come last. */
  function showApps(apps) {
    if (apps === KEEP) { if (!rows.size) { setText(none, "App volumes are not available right now."); none.hidden = false; } return; }
    const here = new Set(apps.map((a) => a.id));
    for (const [id, row] of rows) if (!here.has(id) && !row.busy) {
      const focused = row.node.contains(document.activeElement);
      row.node.remove(); rows.delete(id);
      if (focused) (list.querySelector(".slider") ?? all.node).focus();
    }
    for (const a of apps) {
      if (!rows.has(a.id)) { const row = appRow(a); rows.set(a.id, row); list.append(row.node); }
      rows.get(a.id).seen(a);
    }
    setText(none, "No app is playing sound right now."); none.hidden = rows.size > 0;
  }

  let asked = 0;
  /** Each answer is shown when it comes, so a slow one does not hold up the other. The volume of all tells its changes by
   *  event; it is read here only when that is not enough. */
  async function refresh(status = false) {
    clearTimeout(timer);
    const mine = ++asked, show = (name, fn) => read(name).then((v) => { if (!stopped && mine === asked) fn(v); });
    await Promise.all([show("sound_apps", showApps), show("sound_outputs", showOutputs), (status || !heard || master.open || output.open) && readMaster()]);
    if (!stopped && mine === asked) timer = setTimeout(refresh, EVERY_MS);
  }

  const node = mac ? el("section", { class: "cell more sound", role: "dialog", "aria-label": "Sound" }, head("Sound", () => ctx.go("control")), whole, part("snd-out", "Output", outs), rule(), part("snd-apps", "Apps", list), rule(), plain("Sound Settings\u2026", page("sound")))
    : el("div", { class: "col sound" }, back(ctx, "control", "Sound"), part("snd-out", "Output", outs), whole, part("snd-apps", "Apps", list));
  whole.hidden = true;
  // Whatever comes or goes above them moves the pictures of the apps.
  const align = () => sharpen(list, ".app > img"), moved = new ResizeObserver(align);
  for (const n of [node, outs, whole, list]) moved.observe(n);
  await Promise.race([refresh(), new Promise((r) => setTimeout(r, OPEN_MS))]); // what is late comes into the open view
  return { node, ...clothes(ctx), events: { "status-changed": showMaster }, stop() { stopped = true; clearTimeout(timer); moved.disconnect(); },
    ...(mac && { outside() { ctx.go("control"); return true; } }) }; // as in the other sheets of the pieces
}

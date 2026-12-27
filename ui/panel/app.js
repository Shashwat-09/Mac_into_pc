// The app in front, under its name in the menu bar: what it is, its sound, hiding it, ending it.
import { iconUrl, sharp } from "../bridge.js";
import { act, close, el, ic, invoke, KEEP, quiet, say, slider, why } from "./parts.js";
import { isFinder, item, menuOf, nameOf, neighbour, rule, sameOpening, then } from "./menu.js";

// Programs that open their settings with Ctrl and comma.
const COMMA = /[\\/](code|cursor|windowsterminal|slack|discord|obsidian|ms-teams)\.exe$/i;

const WIDE = 251;
let kept = null; // the error sentence on show while the view is built anew
let page = null; // "about": the card in the place of the menu

export default async function app(ctx) {
  const was = page; page = null;
  const [front, all, sounds] = await Promise.all([quiet("front"), quiet("windows"), quiet("sound_apps")]);
  let volume = null, late = false;
  const again = () => {
    if (volume?.dragging) { late = true; return; } // not under the mouse
    const n = document.querySelector("#view .oops");
    if (n) kept = { key: n.dataset.for, text: n.textContent, act: n.dataset.act, until: n.until };
    ctx.again();
  };
  const events = { "front-changed": again, "windows-changed": again };
  if (front === KEEP || all === KEEP) return menuOf("App", [el("p", { class: "none" }, "Windows are not available right now.")], { events });

  const finder = isFinder(front), name = nameOf(front), exe = front?.exe ?? "";
  const same = finder ? isFinder : (w) => front.target ? w.target === front.target : w.app_name === front.app_name;
  const wins = all.filter(same), others = all.filter((w) => !same(w) && !w.minimized);
  if (front && !wins.some((w) => w.hwnd === front.hwnd)) wins.push(front);
  if (was === "about") return about(front, name, wins.length);
  const top = front && await quiet("window_top", { hwnd: front.hwnd }) === true;

  /** One action for many windows. Closes the panel when all of them did it. */
  const each = async (b, list, action, none, some) => {
    const open = sameOpening(), one = (w) => invoke("window_action", { hwnd: w.hwnd, action }), done = [];
    if (action === "focus") for (const w of list) done.push(...await Promise.allSettled([one(w)])); // the last one ends in front
    else done.push(...await Promise.allSettled(list.map(one)));
    const bad = done.filter((r) => r.status === "rejected");
    if (!bad.length) { if (open()) close(); }
    else say(b, why(bad[0].reason, bad.length === list.length ? none : some));
  };

  function sound(s) {
    const send = (anchor, patch) => act(anchor, "The volume of this app did not change.", "sound_set_app", { id: s.id, level: null, muted: null, ...patch });
    volume = slider({ label: `Volume of ${name}`, icon: "volume", change: async (level, dragging) => {
      if (dragging) { quiet("sound_set_app", { id: s.id, level, muted: null }); return; } // the end of the drag decides
      if (await send(volume.node, { level })) s.level = level; else if (!volume.dragging) volume.set(s.level);
      if (late) { late = false; again(); }
    } });
    volume.node.dataset.key = "volume";
    const mute = el("button", { class: "round s", role: "switch", "aria-label": `Mute ${name}`, title: `Mute ${name}`, "data-key": "mute", onclick: async () => {
      const muted = !s.muted;
      show(muted);
      if (!await send(mute, { muted })) show(!muted);
    } }, ic("mute"));
    const show = (muted) => { s.muted = muted; mute.setAttribute("aria-checked", String(muted)); volume.icon(muted ? "mute" : "volume"); volume.node.classList.toggle("off", muted); };
    volume.set(s.level); show(s.muted);
    return el("div", { class: "app-volume" }, el("span", { class: "cap" }, "Volume"), el("div", { class: "line" }, volume.node, mute));
  }

  const settings = finder ? (ctx.settings?.finder === false ? then("The settings of the Finder could not open.", "launch", { target: "control.exe", args: "folders" }) : then("The settings of the Finder could not open.", "open_window", { name: "settings", page: "Finder" }))
    : COMMA.test(exe) ? then("The settings could not open.", "menu_do", { what: `settings:${front.hwnd}` }) : null;
  const onTop = async (b) => { if (await act(b, "That window could not be kept on top.", "set_window_top", { hwnd: front.hwnd, on: !top })) ctx.again(); };
  const s = sounds !== KEEP && exe && sounds.find((a) => a.exe.toLowerCase() === exe.toLowerCase());
  const ours = front?.aumid === "MacIntoPc.Settings", packaged = !exe || ours || /[\\/]WindowsApps[\\/]/i.test(exe); // Windows keeps that folder closed
  const open = wins.filter((w) => !w.minimized), hidden = all.filter((w) => w.minimized);
  /** Everything that was hidden comes back; the app in front stays in front. */
  const showAll = (b) => each(b, [...hidden, ...(front && !front.minimized ? [front] : [])], "focus", "The windows could not be shown.", "Some windows could not be shown.");
  const full = finder && await quiet("bin_state");
  // What the Mac does not have in this menu.
  const services = [
    ...(s ? [sound(s), rule()] : []),
    ...(front ? [item("Keep on Top", "", onTop, "", { on: top })] : []),
    ...(packaged || finder ? [] : [item("Show in Finder", "", then("That file could not be shown.", "reveal", { path: exe }))]),
  ];

  const made = await menuOf(name, [
    item(`About ${name}`, "", () => { page = "about"; ctx.again(); }), rule(),
    ...(settings ? [item("Settings\u2026", "cog", settings, finder ? "" : "Ctrl+,"), rule()] : []),
    ...(finder ? [item("Empty Trash\u2026", "", then("The Trash could not be emptied.", "menu_ask", { what: "empty-trash" }), "", { off: full === KEEP || !full?.items }), rule()] : []),
    item("Services", "", () => {}, "", { off: !services.length, sub: services }), rule(),
    item(`Hide ${name}`, "", (b) => each(b, open, "minimize", "This app could not be hidden.", "Some of its windows could not be hidden."), "", { off: !open.length }),
    item("Hide Others", "", (b) => each(b, others, "minimize", "The other apps could not be hidden.", "Some windows could not be hidden."), "", { off: !others.length }),
    item("Show All", "", showAll, "", { off: !hidden.length }),
    // The keys close one window only.
    ...(finder ? [] : [rule(), item(`Quit ${name}`, "", (b) => each(b, wins, "close", "This app did not quit.", "Some of its windows did not close."), wins.length === 1 ? "Alt+F4" : "")]),
  ], { events, ctx, wide: WIDE, slim: true });

  // The same sentence at the same place until the same end, once this node is on the page.
  if (kept) setTimeout(() => {
    if (!made.node.isConnected || !kept) return;
    const a = made.node.querySelector(`[data-key="${CSS.escape(kept.key)}"]`);
    if (a) say(a, kept.text, kept.act, { ms: kept.until - performance.now(), scroll: false });
    kept = null;
  });
  return made;
}

function about(front, name, count) {
  const path = front?.exe ?? "";
  return { width: 260, keys: neighbour, node: el("div", { class: "about", role: "group", "aria-label": `About ${name}` }, el("img", { src: iconUrl(front?.target || path || "C:\\Windows\\explorer.exe", sharp(64)), alt: "", draggable: "false" }), el("h1", { class: "cut" }, name),
    el("p", { class: "cap" }, count === 1 ? "1 window" : `${count} windows`), ...(path ? [el("p", { class: "cap" }, path)] : [])) };
}

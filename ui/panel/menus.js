// File, Edit, View, Go, Window and Help of the app in front. A line: name, what it does, shortcut, sign (only where the Mac has one);
// null: a line between, a word: a small head.
// The words are those of app/src/menus.rs (a test there reads this file): "do:word" presses keys in the app or moves its window,
// "tell:word" goes to our own Finder, "go:word" is a place.
import { act, close, el, invoke, KEEP, quiet, say, why } from "./parts.js";
import { head, isFinder, isOurs, isSettings, item, menuOf, nameOf, neighbour, recentFolders, rule, sameOpening, screen, then, waits } from "./menu.js";

const FILE = [
  ["New Window", "do:new-window", "Ctrl+N"], ["New Tab", "do:new-tab", "Ctrl+T"], ["Open\u2026", "do:open", "Ctrl+O"], null,
  ["Close Window", "do:close-window", "Alt+F4"], ["Save", "do:save", "Ctrl+S"], ["Save As\u2026", "do:save-as", "Ctrl+Shift+S"], null,
  ["Print\u2026", "do:print", "Ctrl+P"],
];
// File Explorer in front: it hears keys.
const EXPLORER_FILE = [
  ["New Finder Window", "do:new-window", "Ctrl+N"], ["New Folder", "do:new-folder", "Ctrl+Shift+N"], ["New Tab", "do:new-tab", "Ctrl+T"], ["Close Window", "do:close-window", "Alt+F4"], null,
  ["Get Info", "do:get-info", "Alt+Enter"], null,
  ["Move to Trash", "do:to-bin", "Del", "bin"],
];
const NEW_WINDOW = ["New Finder Window", "go:window"];
// Our own Finder in front, or the desktop.
const FINDER_FILE = [
  NEW_WINDOW, ["New Folder", "tell:new-folder", "Ctrl+Shift+N"], ["New Tab", "tell:new-tab", "Ctrl+T"], ["Open", "tell:open", "Ctrl+O"],
  ["Close Tab", "tell:close-tab", "Ctrl+W"], ["Close Window", "do:close-window", "Alt+F4"], null,
  ["Get Info", "tell:get-info", "Ctrl+I"], ["Rename", "tell:rename", "Enter"], ["Duplicate", "tell:duplicate", "Ctrl+D"], ["Quick Look", "tell:preview", "Space"], null,
  ["Move to Trash", "tell:to-bin", "Del", "bin"], null,
  ["Find\u2026", "tell:find", "Ctrl+F"],
];
const FINDER_EDIT = [
  ["Undo", "tell:undo", "Ctrl+Z"], null,
  ["Cut", "tell:cut", "Ctrl+X"], ["Copy", "tell:copy", "Ctrl+C"], ["Paste", "tell:paste", "Ctrl+V"], ["Select All", "tell:select-all", "Ctrl+A"],
];
const EDIT = [
  ["Undo", "do:undo", "Ctrl+Z"], ["Redo", "do:redo", "Ctrl+Y"], null,
  ["Cut", "do:cut", "Ctrl+X"], ["Copy", "do:copy", "Ctrl+C"], ["Paste", "do:paste", "Ctrl+V"], ["Select All", "do:select-all", "Ctrl+A"], null,
  ["Find\u2026", "do:find", "Ctrl+F"], null,
  ["Emoji & Symbols", "do:emoji", "Win+."],
];
const SCREEN = [["Reload", "do:reload", "F5"], ["Enter Full Screen", "do:full-screen", "F11"], null, ["Show Desktop", "do:show-desktop", "Win+D"]];
const VIEW = [["Zoom In", "do:zoom-in", "Ctrl++"], ["Zoom Out", "do:zoom-out", "Ctrl+-"], ["Actual Size", "do:actual-size", "Ctrl+0"], null, ...SCREEN];
const FINDER_VIEW = [
  ["as Icons", "tell:as-icons", "Ctrl+1"], ["as List", "tell:as-list", "Ctrl+2"], ["as Columns", "tell:as-columns", "Ctrl+3"], ["as Gallery", "tell:as-gallery", "Ctrl+4"], null,
  ["Show Sidebar", "tell:sidebar"], ["Show Path Bar", "tell:path-bar"], ["Show Status Bar", "tell:status-bar"], ["Show Preview", "tell:preview-pane", "Ctrl+Shift+P"], ["Show Hidden Files", "tell:hidden", "Ctrl+Shift+."], null,
  ["Enter Full Screen", "do:fill-screen"], null, ["Show Desktop", "do:show-desktop", "Win+D"],
];
const EXPLORER_VIEW = [
  ["as Icons", "do:as-icons", "Ctrl+Shift+2"], ["as List", "do:as-list", "Ctrl+Shift+6"], ["as Columns", "do:as-columns", "Ctrl+Shift+5"], null,
  ["Show Preview", "do:preview", "Alt+P"], null, ...SCREEN,
];
const FINDER_STEPS = [["Back", "tell:back", "Ctrl+["], ["Forward", "tell:forward", "Ctrl+]"], ["Enclosing Folder", "tell:up", "Ctrl+Up"], null];
const EXPLORER_STEPS = [["Back", "do:back", "Alt+Left"], ["Forward", "do:forward", "Alt+Right"], ["Enclosing Folder", "do:up", "Alt+Up"], null];
const PLACES = [
  ["Recents", "go:recents", "", "clock"], ["Documents", "go:documents", "", "file"], ["Desktop", "go:desktop", "", "dock"], ["Downloads", "go:downloads", "", "download"],
  ["Home", "go:home", "", "house"], ["Computer", "go:computer", "", "laptop"], ["Network", "go:network", "", "globe"], ["Shared", "go:shared", "", "people"],
  ["Applications", "go:applications", "", "apps"], ["Trash", "go:trash", "", "bin"], null,
];
// Numbers in the place of a sign: x, y, width and height of the windows on a small screen, 0 to 1.
const HALF = { left: [0, 0, .46, 1], right: [.54, 0, .46, 1], top: [0, 0, 1, .44], bottom: [0, .56, 1, .44] };
const QUARTER = [[0, 0, .46, .44], [.54, 0, .46, .44], [0, .56, .46, .44], [.54, .56, .46, .44]];
const MOVE = [
  "Halves", ["Left", "do:left-side", "", [HALF.left]], ["Right", "do:right-side", "", [HALF.right]], ["Top", "do:top-side", "", [HALF.top]], ["Bottom", "do:bottom-side", "", [HALF.bottom]], null,
  "Quarters", ["Top Left", "do:top-left", "", [QUARTER[0]]], ["Top Right", "do:top-right", "", [QUARTER[1]]], ["Bottom Left", "do:bottom-left", "", [QUARTER[2]]], ["Bottom Right", "do:bottom-right", "", [QUARTER[3]]], null,
  "Arrange", ["Left & Right", "do:left-right", "", [HALF.left, HALF.right]], ["Right & Left", "do:right-left", "", [HALF.left, HALF.right]], ["Top & Bottom", "do:top-bottom", "", [HALF.top, HALF.bottom]], ["Quarters", "do:quarters", "", QUARTER], null,
  ["Return to Previous Size", "do:previous-size"],
];
const windowLines = (full) => [
  ["Minimize", "do:minimize", "Win+Down"], ["Zoom", "do:zoom", "Win+Up"], ["Fill", "do:fill", "", [[0, 0, 1, 1]]], ["Center", "do:center", "", [[.22, .2, .56, .6]]], null,
  ["Move & Resize", MOVE, "", [HALF.left]], full, null,
  ["Bring All to Front", "do:bring-all"],
];
const FULL = ["Full Screen", "do:full-screen", "F11", "expand"], FINDER_FULL = ["Full Screen", "do:fill-screen", "", "expand"];
// Our settings in front: the window has one size, and nothing in it to open, save or print.
const SETTINGS_FILE = [["Close Window", "do:close-window", "Alt+F4"]];
const NEEDS_NO_APP = "show-desktop";

let page = null; // "keys": the list of shortcuts in the place of the Help menu; "path" and "server": where to go, in the place of Go

/** One command at a time: a double click must not paste twice. The app closes the menu itself, before it presses keys.
 *  front: the window this menu was built for; if another one is in front by then, nothing happens. */
function command(what, front) {
  let sent = false;
  return async (b) => {
    if (sent) return;
    sent = true;
    const same = sameOpening();
    try { await invoke("menu_do", { what: front ? `${what}:${front.hwnd}` : what }); if (same()) close(); }
    catch (e) { if (same()) say(b, why(e, "That did not work."), "menu"); } // closed by now: the menu bar says it
    sent = false;
  };
}
const line = (front) => (l) => {
  if (!l) return rule();
  if (typeof l === "string") return head(l);
  const [label, what, hint = "", icon = "", more] = l, sign = Array.isArray(icon) ? screen(...icon) : icon;
  if (more?.sub) return item(label, sign, () => {}, "", more);
  if (Array.isArray(what)) return item(label, sign, () => {}, "", { off: !front, sub: what.map(line(front)) });
  if (typeof what === "function") return item(label, sign, what, hint, more);
  if (/^go:/.test(what)) return item(label, sign, then("That could not be opened.", "menu_do", { what }), hint);
  const word = what.replace(/^do:/, "");
  return item(label, sign, command(word, front), hint, { off: !front && word !== NEEDS_NO_APP });
};

async function windowsOf(front) {
  const all = await quiet("windows");
  if (all === KEEP) return [];
  const same = isFinder(front) ? isFinder : (w) => front.target ? w.target === front.target : w.app_name === front.app_name;
  // By age and not by who is in front, so that the lines do not change places.
  const list = all.filter(same).sort((a, b) => a.hwnd - b.hwnd).map((w) => {
    const on = w.hwnd === front?.hwnd, open = then("That window could not come to the front.", "window_action", { hwnd: w.hwnd, action: "focus" });
    return [w.title || w.app_name, open, w.minimized ? "Minimized" : "", "", { on, key: "w" + w.hwnd }];
  });
  return list.length ? [null, ...list] : [];
}

function help(ctx, name, own) {
  const keys = ["Keyboard Shortcuts of Mac_into_pc", () => { page = "keys"; ctx.again(); }];
  if (own) return [keys];
  const q = name === "Finder" ? "Windows File Explorer help" : `${name} Windows help`;
  return [
    [`${name} Help`, then("The browser did not open.", "launch", { target: "https://www.google.com/search?q=" + encodeURIComponent(q) })], null,
    keys,
  ];
}
async function shortcuts(ctx) {
  const got = await quiet("get_settings"), s = got === KEEP ? {} : got;
  const list = [["Search", s.win_key ? "Windows key" : "Alt+Space"], ...(s.space_preview === false ? [] : [["Quick Look", "Space"]]),
    ...(s.screenshots === false ? [] : [["Picture of the Screen", "Alt+Shift+3"], ["Picture of an Area", "Alt+Shift+4"], ["Screenshot Bar", "Alt+Shift+5"]]), ["Next Menu", "Right"], ["Close a Menu", "Esc"],
    ...(await quiet("force_key") === true ? [["Force Quit", "Ctrl+Alt+Esc"]] : []), ...(s.switcher === false ? [] : [["Next App", "Alt+Tab"]]), ...(s.mission === false ? [] : [["Mission Control", "Win+Tab"]])];
  const lines = list.map(([what, keys]) => el("div", { class: "row" }, el("dt", { class: "cut" }, what), el("dd", { class: "end" }, keys)));
  return menuOf("Keyboard Shortcuts of Mac_into_pc", [item("Help", "back", () => ctx.again(), "", { key: "back" }), rule(), el("dl", { class: "keys" }, ...lines), ...(waits(s) ? [el("p", { class: "none" }, "Most of these keys work after Start in the welcome window.")] : [])]);
}

/** "Go to Folder" and "Connect to Server": a field for a path. */
function whereTo(ctx, server) {
  const text = server ? ["Connect to Server", "Connect", "\\\\server\\folder"] : ["Go to Folder", "Go", "C:\\Projects or ~\\Pictures"];
  const field = el("input", { class: "field", type: "text", placeholder: text[2], "aria-label": text[0], autocomplete: "off", spellcheck: "false", maxlength: "400" });
  const fail = server ? "That server did not answer." : "That folder could not be opened.";
  const go = async () => { const same = sameOpening(); if (field.value.trim() && await act(field, fail, "menu_do", { what: "to:" + field.value }) && same()) close(); };
  field.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.repeat) { e.preventDefault(); go(); } });
  setTimeout(() => field.focus());   // once it is on the page
  return { width: 300, keys: neighbour, node: el("div", { class: "card-of", role: "group", "aria-label": text[0] }, el("b", {}, text[0]), field,
    el("div", { class: "two" }, el("button", { class: "btn", onclick: () => ctx.again() }, "Cancel"), el("button", { class: "btn main", onclick: go }, text[1]))) };
}

/** Which Finder the menus are for: "ours" (also on the desktop while folders open in it), "explorer", or none. */
const sortOf = (front, on) => isOurs(front) || (!front && on) ? "ours" : isFinder(front) ? "explorer" : "";
const explorerFile = (front, on) => on || !front ? [NEW_WINDOW, ...EXPLORER_FILE.slice(1)] : EXPLORER_FILE;   // nobody in front: no window to press Ctrl+N in

export default async function menus(ctx) {
  const was = page; page = null;
  if (ctx.view === "help" && was === "keys") return shortcuts(ctx);
  if (ctx.view === "go" && was) return whereTo(ctx, was === "server");
  const [got, s] = await Promise.all([quiet("front"), quiet("get_settings")]), front = got === KEEP ? null : got, on = s === KEEP || s.finder !== false, sort = sortOf(front, on);
  const pick = (ours, explorer, other) => ({ ours, explorer })[sort] ?? other, own = isSettings(front);
  const mission = [null, ["Mission Control", then("Mission Control could not open.", "mission_open"), s === KEEP || s.mission === false ? "" : "Win+Tab", "", { off: waits(s) }]];
  const folders = ctx.view === "go" ? await recentFolders() : [];
  const lines = {
    file: () => pick(FINDER_FILE, explorerFile(front, on), own ? SETTINGS_FILE : FILE), edit: () => pick(FINDER_EDIT, EDIT, EDIT), view: () => pick(FINDER_VIEW, EXPLORER_VIEW, VIEW),
    go: () => [...pick(FINDER_STEPS, EXPLORER_STEPS, []), ...PLACES, ["Recent Folders", [], "", "", { sub: folders }], null,
      ["Go to Folder\u2026", () => { page = "path"; ctx.again(); }], ["Connect to Server\u2026", () => { page = "server"; ctx.again(); }]],
    window: async () => [...(own ? mission.slice(1) : [...windowLines(sort === "ours" ? FINDER_FULL : FULL), ...mission]), ...await windowsOf(front)], help: () => help(ctx, nameOf(front), own),
  }[ctx.view];
  const again = () => ctx.again();
  // A window that opens, closes or gets another title while the list of windows is on show.
  const events = ctx.view === "window" ? { "windows-changed": again, "front-changed": again } : {};
  return menuOf(ctx.view[0].toUpperCase() + ctx.view.slice(1), (await lines()).map(line(front)), { events, ctx, wide: ctx.view === "go" ? 237 : 0 });
}

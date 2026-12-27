// Work with files. `file_do` and `file_drag` listen only to the Finder, so the desktop asks its own part (app/src/desktop.rs),
// which does the same and tells what is new with an event.
import { call, on } from "../bridge.js";

// The numbers go on after the page was made anew: an answer to the old page may still come.
const waits = new Map(); let turn = Date.now() * 1000;
const heard = on("desktop-did", (d) => waits.get(d?.id)?.(d.made ?? []));
async function ask(word, args) {
  await heard; const id = ++turn, told = new Promise((r) => waits.set(id, r));
  try { await call("desktop_menu", { what: `${word} ${JSON.stringify({ id, ...args })}` }); return await told; } finally { waits.delete(id); }
}
/** The paths that are new or changed. It ends when all is done, also minutes later when the person is asked about a taken name.
    Fails with a sentence, or with "" when the person said stop, or no to a question of Windows. */
export const fileDo = (what, paths, { to = null, name = null } = {}) => ask("do", { what, paths, to, name });
/** Which of these hidden files may show: never those that Windows hides from everybody. */
export const faint = (paths) => ask("faint", { paths });
/** "out" as soon as the mouse is over another window, "here" when the button was let go before. */
export const fileOut = () => ask("out", { paths: [] }).then((m) => m[0]);
/** "copy", "move", "link" or "none", once the person let go. */
export const fileDrag = (paths) => ask("drag", { paths }).then((m) => m[0] ?? "none");

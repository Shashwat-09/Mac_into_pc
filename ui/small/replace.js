// A name is taken: keep both, stop, replace, and for two folders also merge. arg: { work, ask } of app/src/finder.rs, which waits for the answer.
// Nothing has been copied yet when this is asked. What is replaced goes into the Trash.
import { call } from "../bridge.js";
import { el, icon, lights, middle } from "./copy.js";

export const title = "", width = 404, css = true;
/** The question as the Mac puts it. */
export function question(s) {
  const doing = s.moves ? "moving" : "copying", there = s.newer == null ? "An" : s.newer ? "An older" : "A newer", one = s.newer == null ? "one" : s.newer ? "newer one" : "older one";
  return `${there} item named \u201c${s.name}\u201d already exists in this location. Do you want to replace it with the ${one} you\u2019re ${doing}?`;
}

export async function show(page, arg, { close }) {
  const s = await call("replace_state", arg);
  if (!s) return close();   // nobody waits any more
  document.body.classList.add("asking");
  lights(null, "lit");
  const ask = el("div", "ask"), pic = el("div", "pic"), text = el("p", "q", question(s)), row = el("div", "acts"), oops = el("p", "oops"); let tick = null, sent = false;
  document.title = "Replace"; document.getElementById("frame").setAttribute("role", "alertdialog"); document.getElementById("frame").setAttribute("aria-describedby", text.id = "q");
  pic.append(icon(s.path, 32, s.folders), el("i", "care"));
  oops.setAttribute("role", "alert"); oops.hidden = true;
  if (s.more) {
    const all = el("label", "all"), box = el("button", "tick"); box.type = "button"; box.setAttribute("role", "checkbox"); box.setAttribute("aria-checked", "false");
    box.addEventListener("click", () => box.setAttribute("aria-checked", String(box.ariaChecked !== "true")));
    all.append(box, el("span", "", "Apply to All")); row.append(all); tick = box;
  }
  const answer = async (how) => {
    if (sent) return; sent = true;
    try { await call("replace_answer", { ...arg, how, all: tick?.ariaChecked === "true" }); close(); }
    catch { sent = false; oops.textContent = "Your answer did not arrive. Try again."; oops.hidden = false; }
  };
  const put = (name, how, why) => { const b = el("button", "btn", name); b.type = "button"; b.title = why; b.addEventListener("click", () => answer(how)); row.append(b); return b; };
  if (s.folders) put("Merge", "merge", "Both contents in one folder");
  put("Keep Both", "both", "The new one gets another name");
  const stop = put("Stop", "stop", "Nothing is copied or moved");
  put("Replace", "replace", "What is there now goes into the Trash");
  row.classList.toggle("four", !!s.folders);
  // Escape says stop, before small.js closes the window without a word.
  addEventListener("keydown", (e) => {
    if (e.key === "Escape" || (e.ctrlKey && e.key.toLowerCase() === "w")) { e.preventDefault(); answer("stop"); }
    else if (["ArrowLeft", "ArrowRight"].includes(e.key)) { const all = [...row.querySelectorAll("button")], i = all.indexOf(document.activeElement); all[(i + (e.key === "ArrowLeft" ? -1 : 1) + all.length) % all.length].focus(); e.preventDefault(); }
  }, true);
  ask.append(pic, text, oops, row); page.replaceChildren(ask);
  // A name so long that the question would lose its end loses its middle instead.
  const short = () => { for (const most of [170, 130, 90, 60, 40]) { if (text.scrollHeight <= text.clientHeight + 1) return; text.textContent = question({ ...s, name: middle(s.name, most) }); text.title = s.name; } };
  short(); document.fonts.ready.then(short);
  // No answer is the usual one, as on the Mac; the keyboard starts at the one that does no harm.
  stop.focus({ focusVisible: false });
}

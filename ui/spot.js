// What the search and the Applications sheet share: their glass, and the caret of the field.
import { el, listen } from "./panel/parts.js";
import { popup } from "./popup.js";

const asks = ["(prefers-reduced-transparency: reduce)", "(prefers-contrast: more)", "(forced-colors: active)"].map((q) => matchMedia(q));

/** The popup on the clear glass of the Control Center, with white words in both themes, as on the Mac. CAP holds the brightest
    places back, and spot.css puts a soft shade behind the letters, so every word has 4.5:1. Who wants plain grounds gets the sheet of the theme.
    more: what else popup() should know, as the numbers of another glass. */
const CAP = .18;
export function spot(sheet, width, dressed, more = {}) {
  let d = null;
  dressed.then((v) => { d = v; });
  const clear = () => d?.settings()?.skin !== "solid" && !asks.some((q) => q.matches);
  const pop = popup(sheet, { width, dressed, clear, cap: CAP, tone: () => clear() ? "dark!" : "auto", ...more });
  listen("settings-changed", () => { if (pop.open) pop.draw(); });
  return pop;
}

/** The Mac's caret is a bar 2 wide; that of the browser is a hair. This one stands where the text up to the caret ends. For words that run
    from right to left, while letters are being composed and in contrast themes the browser's own stays. Returns a function to call after the text was set by the page. */
export function caret(input) {
  const bar = el("i", { class: "caret", "aria-hidden": "true" }), ruler = el("span", { class: "ruler", "aria-hidden": "true" }, "");
  input.after(bar, ruler);
  let composing = false, next = 0;
  const place = () => {
    next = 0;
    const text = input.value, at = input.selectionStart, own = !composing && !asks[2].matches && !/[\u0590-\u08ff\ufb1d-\ufefc]/.test(text);
    input.classList.toggle("own-caret", own);
    bar.hidden = !own || document.activeElement !== input || at !== input.selectionEnd;
    if (bar.hidden) return;
    let x = -3;                                         // before the grey word of an empty field
    if (text) {
      ruler.textContent = text;
      const r = document.createRange();
      r.setStart(ruler.firstChild, 0); r.setEnd(ruler.firstChild, at);
      x = r.getBoundingClientRect().width - input.scrollLeft;
    }
    bar.style.left = Math.round((input.offsetLeft + Math.min(Math.max(x, -3), input.clientWidth)) * devicePixelRatio) / devicePixelRatio + "px";
    bar.style.animation = "none"; void bar.offsetWidth; bar.style.animation = "";    // it is always there right after a key
  };
  const soon = () => { next ||= requestAnimationFrame(place); };
  for (const e of ["input", "focus", "blur", "scroll", "select"]) input.addEventListener(e, soon);
  input.addEventListener("compositionstart", () => { composing = true; place(); });
  input.addEventListener("compositionend", () => { composing = false; soon(); });
  document.addEventListener("selectionchange", soon);
  new ResizeObserver(soon).observe(input);
  soon();
  return soon;
}

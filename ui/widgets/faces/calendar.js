// The date and the month. A click anywhere opens Today; the large one turns its months.
import { el, ic, setText } from "../kit.js";

/** The whole card as one button under the drawing, so that lists and buttons can lie over it. The panel opens at the right end of the menu bar:
 *  the app moves one that would stand outside of the screen to its edge. */
export const opener = (ctx, view, sentence, instead = () => false) => el("button", { class: "wt-all", onclick: () => instead() || ctx.act(sentence, "open_panel", { view, x: ctx.side ? screen.width : innerWidth }) });

const words = (d, o) => d.toLocaleDateString("en-US", o);
/** The words are English, the first day of the week and the weekend are those of the user's language. 0 = Sunday, as in Date. */
function week() {
  try { const l = new Intl.Locale(navigator.language), w = l.getWeekInfo?.() ?? l.weekInfo; return { first: w.firstDay % 7, end: w.weekend.map((n) => n % 7) }; } catch { return { first: 1, end: [0, 6] }; }
}
/** The month of `d` with as many weeks as it has, four to six. `today` is marked when it is in this month. */
function month(d, today, how) {
  const { first, end } = week(), y = d.getFullYear(), m = d.getMonth(), lead = (new Date(y, m, 1).getDay() - first + 7) % 7, last = new Date(y, m + 1, 0).getDate();
  const now = today.getFullYear() === y && today.getMonth() === m ? today.getDate() : null, seven = [0, 1, 2, 3, 4, 5, 6], quiet = (i) => end.includes((first + i) % 7) ? "wt-end" : null;
  const cell = (i, n) => el("span", { class: n === now ? "wt-now" : quiet(i) }, n > 0 && n <= last ? String(n) : "");
  return [el("div", { class: "wt-week wt-names" }, ...seven.map((i) => el("span", { class: quiet(i) }, words(new Date(2026, 1, 1 + first + i), { weekday: how })))),
    ...Array.from({ length: Math.ceil((lead + last) / 7) }, (_, w) => el("div", { class: "wt-week" }, ...seven.map((i) => cell(i, w * 7 + i - lead + 1))))];
}

export const calendar = {
  kind: "calendar", name: "Calendar", says: "Today's date and the whole month.", sizes: ["s", "m", "l"],
  make(ctx) {
    const l = ctx.size === "l", open = opener(ctx, "today", "The calendar could not open."), grid = el("div", { class: "wt-month" }), weekday = el("b", { class: "wt-weekday" });
    let today = null, turned = 0; // months away from this one
    const name = el("span"), year = el("span", { class: "wt-year" }), title = el(l ? "h2" : "span", { class: "wt-title", "aria-live": l && "polite" }, name, " ", year), day = el("b", { class: "wt-day" });
    function draw() {
      const d = new Date(today.getFullYear(), today.getMonth() + turned, 1);
      grid.replaceChildren(...month(d, today, l ? "short" : "narrow"));
      open.setAttribute("aria-label", `Today is ${words(today, { weekday: "long", month: "long", day: "numeric", year: "numeric" })}. Open Today`);
      setText(weekday, words(today, ctx.size === "s" ? { month: "long" } : { weekday: "long" })); setText(day, String(today.getDate()));
      setText(name, words(d, { month: "long" })); setText(year, String(d.getFullYear()));
      if (l) { home.hidden = !turned; grid.setAttribute("aria-label", `${words(d, { month: "long", year: "numeric" })} begins on a ${words(d, { weekday: "long" })}`); }
    }
    const go = (n) => { turned = n; draw(); }, arrow = (label, sign, by) => el("button", { class: "wt-turn", "aria-label": label, title: label, onclick: () => go(turned + by) }, ic(sign));
    const back = arrow("Previous Month", "left", -1), home = el("button", { class: "wt-home", onclick: () => { if (document.activeElement === home) back.focus(); go(0); } }, "Today");
    const node = l ? [open, el("div", { class: "wt-head" }, title, home, back, arrow("Next Month", "right", 1)), grid]
      : ctx.size === "m" ? [open, el("div", { class: "wt-date", "aria-hidden": "true" }, weekday, day, title), grid] : [open, el("div", { class: "wt-head", "aria-hidden": "true" }, weekday), grid];
    grid.setAttribute(...(l ? ["role", "img"] : ["aria-hidden", "true"]));
    // Asked each minute, not once at midnight: so the PC may sleep over it, or travel.
    ctx.every("minute", (d) => { if (today?.toDateString() === d.toDateString()) return; today = d; turned = 0; draw(); });
    return { node };
  },
};

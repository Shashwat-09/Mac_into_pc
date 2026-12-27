// The sheet of the first start, like the ones the Mac shows after setting up: what Mac_into_pc is about to change, each with a switch.
import { el, ic, setText } from "../panel/parts.js";
import { chip } from "./art.js";
import { build, busy, drawn, flip, hush, save, say, waiting, wishes } from "./controls.js";
import { logo } from "./pages.js";

/** cover: the dim ground, sheet: the dialog. still(yes): the window behind rests. */
export function welcome(cover, sheet, { still, after }) {
  build.page = -1;   // these rows are not for the search
  const self = { on: false, busy: false, started: -Infinity };   // on the screen; its button was pressed; when that was
  /** A setting that is more than on and off keeps its value while its switch is off. */
  const keeps = (last, off) => ({ shown: (v) => { if (v !== off) last = v; return v !== off; }, value: (on) => on ? last : off });
  const offer = (sign, colour, key, name, note, more) => flip(key, name, note, { sign: chip(sign, colour, "m"), ...more });
  const clock = offer("clock", "var(--grey)", "saver_minutes", "Clock after 10 minutes", "When nobody uses the PC. Not a lock.", keeps(10, 0));
  drawn("saver_minutes", (v) => { if (v) setText(clock.label, `Clock after ${v} minute${v === 1 ? "" : "s"}`); });
  const column = (...rows) => el("div", {}, ...rows.map((r) => r.node));
  const offers = el("div", { class: "offers" },
    column(offer("menubar", "#0b0b0c", ["hide_taskbar", "tray"], "Hide the Windows taskbar", "Its small icons move to the menu bar."), offer("windows", "var(--blue)", ["lights", "frames", "caps", "glassy"], "Mac windows and glass", "Buttons at the left, in Chrome too."),
      offer("desktop", "var(--cyan)", "desktop", "Mac icons on the desktop", "Those of Windows hide until you quit."), offer("dock", "#0b0b0c", "genie", "Windows pour into the Dock", "When you minimize them."), offer("hand", "var(--grey)", "cursor", "Mac pointers", "A pointer set you chose yourself stays."), clock),
    column(offer("folder", "var(--blue)", ["finder", "folders"], "Folders open in the Finder", "With Win + E and from other programs too."), offer("grid", "var(--indigo)", ["switcher", "mission"], "Alt + Tab and Win + Tab", "A row of open apps, and Mission Control."),
      offer("eye", "var(--grey)", "space_preview", "Space for Quick Look", "On a file selected in File Explorer."), offer("bell", "var(--red)", "banners", "Mac message banners", "In place of those of Windows.", keeps("mac", "windows")),
      offer("volume", "var(--pink)", "hud", "Volume keys show the Mac sheet", "In place of the sheet of Windows."), offer("power", "var(--green)", "autostart", "Start with Windows", "Mac_into_pc is there when you sign in.")));
  const next = el("button", { class: "btn main" }, "Start"), at = el("p", { class: "oops", role: "alert" });
  /** With larger text the list is longer than the sheet. This says so above Start until the end is reached. */
  const below = el("button", { class: "btn below-more", tabindex: "-1", "aria-hidden": "true", hidden: true }, "More below", ic("down"));
  const list = el("div", { class: "scroll" }, logo("logo", 64), el("h2", { id: "hello-title" }, "Welcome to Mac_into_pc"),
    el("p", { class: "sub" }, "Nothing has changed yet. This is what Start does: switch off what you do not want."), offers);
  sheet.append(list, el("div", { class: "foot" }, below, el("p", {}, "Alt + Space then opens Spotlight, and Alt + Shift + 3, 4 or 5 takes a screenshot. Nothing is deleted: Quit Mac_into_pc, at the top left, brings back your desktop icons, the taskbar and your windows as they were."), at, next));

  const atEnd = () => { below.style.visibility = list.scrollHeight - list.clientHeight - list.scrollTop < 12 ? "hidden" : ""; };   // its room stays: Start must not move
  const measure = () => {
    if (!self.on) return;
    below.hidden = true;
    below.hidden = list.scrollHeight - list.clientHeight <= 1;
    atEnd();
  };
  below.addEventListener("click", () => list.scrollBy({ top: list.clientHeight * .8, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" }));
  list.addEventListener("scroll", atEnd, { passive: true });
  addEventListener("resize", measure);
  document.fonts.ready.then(measure);

  const greet = (yes) => { self.on = yes; cover.hidden = !yes; document.querySelector(".frame").classList.toggle("asks", yes); still(yes); if (yes) { measure(); next.focus({ preventScroll: true }); } };
  drawn("welcomed", (v) => { if (!v && !self.on) greet(true); });   // once it is up, only its own button takes it away
  /** Start: what the switches show and that the welcome is over are saved together, and only then does anything begin. */
  next.addEventListener("click", () => busy(next, async () => {
    self.busy = true;
    hush();   // not before the click: the sentence going away moves the button from under the pointer
    const wish = Object.fromEntries(wishes.flatMap((of) => of()));
    offers.inert = true; setText(next, "Starting\u2026");
    for (let i = 0; waiting() && i < 100; i++) await new Promise((r) => setTimeout(r, 30));   // a switch of a moment ago must not be saved after this
    self.started = performance.now();
    if (await save({ ...wish, welcomed: true }, null)) { greet(false); after(); }
    else say(at, "This could not be saved, so nothing has changed. Try again.");
    offers.inert = false; setText(next, "Start");
    self.busy = false;
  }));
  return self;
}

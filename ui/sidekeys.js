// The two buttons at the side of the mouse: back and forward, when the button goes up, as in Windows' own folders.
// Heard as pointer events: where a page cancels `pointerdown` (the files of the Finder) no event of the mouse comes after it. What nobody
// has used the browser takes for itself, and then the whole page goes back to the one before it. So none of these is ever left over.
const side = (e) => e.button === 3 || e.button === 4;
/** step(-1) for back, step(1) for forward: once for every press. Not while another button is held, for that is a drag. */
export function sideKeys(step) {
  let down = 0;
  const hush = (e) => { if (side(e)) e.preventDefault(); };
  for (const name of ["mousedown", "mouseup", "auxclick", "pointermove"]) addEventListener(name, hush, true);
  addEventListener("pointerdown", (e) => { hush(e); down = side(e) ? e.button : 0; }, true);
  addEventListener("pointerup", (e) => { hush(e); const was = down; down = 0; if (was && was === e.button) step(was === 3 ? -1 : 1); }, true);
  for (const name of ["pointercancel", "blur"]) addEventListener(name, (e) => { if (e.target === window || name !== "blur") down = 0; }, true);
}

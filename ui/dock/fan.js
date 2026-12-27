// A folder of the Dock as a fan: the files stand above their icon in a gentle bend, each one leans a little more than the one
// below it. Only numbers here and the elements made from them; dock.js opens, places and closes the sheet.
const BEND = .0115;                                // how far the row leans aside, in steps, times the square of the place
const LEAN = 1.3;                                  // degrees more with every place
const NAME = 268, GAP = 10, WORDS = 140;           // the widest name capsule, between it and the picture, and the capsule of the last place
const sin = (deg) => Math.sin(deg * Math.PI / 180), FOOT = .36; // the first place stands this much lower than a step

/** How many places there are and where they stand. tile: size of the Dock (icon_size), room: height above the plate,
 *  x: middle of the icon, wide: width of the window, files: how many there are. One place is always "More in Finder". */
export function plan({ tile, room, x, wide, files, most = 9 }) {
  const size = Math.round(tile * 1.04);
  // The last capsule leans up: its far end reaches higher than the picture beside it.
  const reach = (n) => (room - Math.max(size / 2, sin(LEAN * n) * (size / 2 + GAP + WORDS) + 13)) / (n - FOOT);
  let shown = Math.min(files, most);
  while (shown > 1 && reach(shown + 1) < size * .92) shown--;
  const places = shown + 1, step = Math.min(tile * 1.185, reach(places));
  const turned = x < NAME + size && x < wide / 2;  // no room for names at the left: the whole fan is mirrored
  const free = (turned ? x : wide - x) - size / 2 - 10, last = BEND * step * places ** 2, bend = last > free ? Math.max(0, free / last) : 1;
  const side = turned ? -1 : 1;
  return { size, shown, turned, step, places: Array.from({ length: places }, (_, i) => { const n = i + 1; return { x: side * bend * BEND * step * n * n, y: -(step * (n - FOOT)), lean: side * bend * LEAN * n }; }) };
}

/** Around everything: the sheet, and where the middle of the icon is in it. */
export function box({ size, turned, places }) {
  const last = places.at(-1), names = NAME + GAP + size / 2, far = Math.abs(last.x) + size / 2 + 6, drop = sin(Math.abs(last.lean)) * names;
  return { w: Math.ceil(names + far), h: Math.ceil(-last.y + size / 2 + Math.max(4, drop - size / 2 + 14)), x: Math.ceil(turned ? far : names) };
}

/** Where the mouse finds something, in rects; everywhere else a click goes to the window below. For each place its picture (with the button
 *  at the corner, and so far that it meets the next one) and its name. A name leans and a rect does not, so it is cut into pieces that rise
 *  12 px at the most. b: the box, names: the widths of the capsules, left and top: where the sheet is. */
export function spots({ size, turned, places }, b, names, left, top) {
  return places.flatMap((at, i) => {
    const s = sin(at.lean), up = Math.abs(s), c = Math.cos(at.lean * Math.PI / 180), long = GAP + names[i], n = Math.max(1, Math.ceil(long * up / 12));
    const piece = (d, w, h) => {                   // d: from the middle of the picture, around which the place is turned
      const x = left + b.x + at.x + d * c, y = top + b.h + at.y + d * s, hw = (w * c + h * up) / 2, hh = (w * up + h * c) / 2, l = Math.floor(x - hw), t = Math.floor(y - hh);
      return { x: l, y: t, w: Math.ceil(x + hw) - l, h: Math.ceil(y + hh) - t };
    };
    return [piece(0, size + 14, size + 14), ...Array.from({ length: n }, (_, k) => piece((turned ? 1 : -1) * (size / 2 + long * (k + .5) / n), long / n, 24))];
  });
}

/** Names too long for their capsule lose their middle: the ending tells what it is. font: that of the sheet; weight and room as in .tag. */
export function shorten({ fontSize, fontFamily, letterSpacing }) {
  const pen = document.createElement("canvas").getContext("2d");
  pen.font = `450 ${fontSize} ${fontFamily}`; pen.letterSpacing = letterSpacing === "normal" ? "0px" : letterSpacing;
  const fits = (s) => pen.measureText(s).width <= NAME - 26;
  return (name) => {
    if (fits(name)) return name;
    const all = [...name], cut = (n) => { const end = Math.min(12, n >> 1); return `${all.slice(0, n - end).join("").trimEnd()}\u2026${all.slice(-end).join("").trimStart()}`; };
    let n = Math.min(all.length - 1, 80);
    while (n > 4 && !fits(cut(n))) n--;
    return cut(n);
  };
}

/** They come out of the icon one after the other; the last one stands after 240 ms. */
export function rise(leaves, places) {
  const each = Math.min(9, 72 / Math.max(1, leaves.length - 1));
  leaves.forEach((n, i) => n.animate([{ translate: `${-places[i].x}px ${-places[i].y}px`, scale: .35, opacity: 0 }, { opacity: 1, offset: .55 }, { translate: "0 0", scale: 1, opacity: 1 }], { duration: 168, delay: i * each, easing: "cubic-bezier(.2, .8, .3, 1)", fill: "backwards" }));
}

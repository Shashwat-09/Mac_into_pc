// How bright the picture is under words that stand straight on it: names on the desktop, heads in Notification Center. White words get
// as much shadow as that ground takes and no more, so that it stays as soft as on the Mac.
const W = 96, H = 60, lin = Array.from({ length: 256 }, (_, i) => { const v = i / 255; return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; });
let light = null, lies = null;
/** Reads a small copy of the picture. at: { x, y, w, h } where it lies on the page, css px; without it it covers the page as a wallpaper
 *  does. False when it cannot be read: then every shadow is strong. */
export function look(url, at = null) {
  return new Promise((done) => {
    const im = new Image(); im.crossOrigin = "anonymous";
    im.onerror = () => { light = null; done(false); };
    im.onload = () => {
      try {
        const c = document.createElement("canvas"), x = c.getContext("2d", { willReadFrequently: true }); c.width = W; c.height = H;
        const page = { x: 0, y: 0, w: innerWidth, h: innerHeight }, k = Math.max(page.w / im.naturalWidth, page.h / im.naturalHeight);
        const w = at ? W : im.naturalWidth * k / page.w * W, h = at ? H : im.naturalHeight * k / page.h * H;
        x.drawImage(im, (W - w) / 2, (H - h) / 2, w, h); const d = x.getImageData(0, 0, W, H).data; lies = at ?? page;
        light = Float32Array.from({ length: W * H }, (_, i) => .2126 * lin[d[i * 4]] + .7152 * lin[d[i * 4 + 1]] + .0722 * lin[d[i * 4 + 2]]); done(true);
      } catch { light = null; done(false); }
    };
    im.src = url;
  });
}
/** The darkest and the brightest spot of the picture under a rectangle. */
function ends([x, y, w, h]) {
  let least = 1, most = 0; const cut = (v, n) => Math.max(0, Math.min(n - 1, Math.floor(v * n)));
  for (let j = cut((y - lies.y) / lies.h, H); j <= cut((y + h - lies.y) / lies.h, H); j++) for (let i = cut((x - lies.x) / lies.w, W); i <= cut((x + w - lies.x) / lies.w, W); i++) { const v = light[j * W + i]; least = Math.min(least, v); most = Math.max(most, v); }
  return [least, most];
}
const step = (v) => Math.ceil(Math.min(1, Math.max(0, v)) * 40) / 40;
/** What the words on these rectangles need. `dark`: dark ones, only where `may` allows it and nearly all stand on a bright ground, never
 *  both side by side. `halo`, 0 to 1 for each: how much shadow (or shine, for dark words) brings them to 4.5:1 there. Measured with the
 *  shadows of desktop.css: none is needed up to the grey 125, all of it on white. */
export function words(rects, may = false) {
  if (!light || !rects.length) return { dark: false, halo: rects.map(() => 1) };
  const all = rects.map(ends), dark = may && all.filter(([least]) => least >= .42).length >= rects.length * .9 && all.every(([least]) => least >= .2);
  return { dark, halo: all.map(([least, most]) => dark ? step((.62 - least) / .3) : step((most ** (1 / 2.2) - .49) / .51)) };
}
/** How much of a dark tint white words need on glass over this rectangle, 0 to 1: as clear as they allow. */
export function veil(rect, tint = .022, goal = 4.6) {
  const most = light ? ends(rect)[1] : 1, under = 1.05 / goal - .05, s = (v) => v ** (1 / 2.2);
  return most <= under ? 0 : (s(most) - s(under)) / (s(most) - s(tint));
}

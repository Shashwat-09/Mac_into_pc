// What every glass popup shares: it opens on the still picture of what is behind it, fades, tells its window how high it is,
// and closes on Esc-less clicks beside the sheet.
import { call, live, on, relight } from "./bridge.js";
import { glass, lum } from "./glass.js";

const base = "http://vt.localhost";
const FADE_MS = 200;
/** As in windows_ui.rs: beside a sheet inside its window, how far around it the picture reaches, and how near to the edge of the screen it may come. */
const SIDE = 30, LOOK = 48, EDGE = 14;
/** So many pieces fit on one plate of glass.js. */
const PLATE = 32;
/** sheet: the .sheet.pop element. width: css px, or a function that says so. dressed: the promise of dress(). height: what stands beside
 *  the sheet may be higher than it. outside(e): a press beside the sheet; true: it was for the view, and nothing closes.
 *  clear: () => true while the glass of loose pieces is to be as clear as that of the Control Center. White signs need 3:1 there and the
 *  words bring a soft shade of their own (--pale, panel/controls/mac.css); it needs a tone with "!".
 *  cap: the most light the clear glass lets through (glass.js); with it words need no shade. soft, fit: blur and measured numbers of that glass.
 *  lightest: which of a piece's places, 0 to 1 from dark to light, its shade behind the words is made for.
 *  tone: what "auto" means for this sheet: "auto" (by what lies behind), "light" or "dark". With a "!" at its end it also wins over
 *  the theme: the Control Center of the Mac has white text in both themes.
 *  hang: () => true for a sheet that hangs at the right, under its sign in the menu bar or at the edge of the screen. */
export function popup(sheet, { width, dressed, radius, cover, height = () => 0, outside = () => false, clear = () => false, cap = 0, soft, fit: numbers, lightest = .85, hang = () => false, tone = () => "auto" }) {
  const pane = glass(sheet, { toned: relight, radius, cover });
  let open = false, turn = 0, look = null, closed = -Infinity, lies = null, seen = null, first = null;
  const bare = []; // { glass, laid }
  /** The clear glass: another plate under the same pieces, made when it is first needed; one more for every 32 of them. */
  const plate = (i) => {
    const host = document.createElement("div");
    host.className = "clear loose"; host.setAttribute("aria-hidden", "true");
    host.querySelectorAll = (q) => [...sheet.querySelectorAll(q)].slice(i * PLATE, (i + 1) * PLATE);
    sheet.prepend(host);
    const p = { host, glass: glass(host, { bare: true, cap, soft, fit: numbers, toned: relight }), laid: null };
    new ResizeObserver(shades).observe(host); // after the one of the glass, which has drawn by then
    return p;
  };
  /** The clear glass brings white to 3.1:1 and words need 4.5. What is missing comes from a soft shade behind the letters: --pale says for each
   *  piece how much of it, 0 to 1, by the glass that is really there. */
  const NEAR = 8, dim = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  function shades() {
    const w = Math.ceil(sheet.offsetWidth / NEAR), h = Math.ceil(sheet.offsetHeight / NEAR);
    if (!clear() || !w || !h) return;
    dim.canvas.width = w; dim.canvas.height = h;
    for (const p of bare) if (!p.host.hidden && p.host.firstChild.width) dim.drawImage(p.host.firstChild, 0, 0, w, h);
    const d = dim.getImageData(0, 0, w, h).data, s = sheet.getBoundingClientRect(), k = sheet.offsetWidth / s.width / NEAR;
    for (const c of sheet.querySelectorAll(".cell")) {
      const b = c.getBoundingClientRect(), all = [];
      for (let y = Math.max(0, Math.round((b.top - s.top) * k)); y < Math.min(h, (b.bottom - s.top) * k); y++)
        for (let x = Math.max(0, Math.round((b.left - s.left) * k)); x < Math.min(w, (b.right - s.left) * k); x++) { const i = (y * w + x) * 4; if (d[i + 3] > 250) all.push(lum([d[i], d[i + 1], d[i + 2]])); }
      if (!all.length) continue;
      const light = all.sort((a, b) => a - b)[Math.floor(all.length * lightest)];
      c.style.setProperty("--pale", Math.max(0, Math.min(1, (4.7 - 1.05 / (light + .05)) / 1.6)).toFixed(2));
    }
  }
  const wide = () => typeof width === "function" ? width() : width;
  /** Rust takes the picture before it knows how wide the page makes the sheet. So a sheet that hangs at the right never makes its window
   *  narrower than it was then, but stands at the right in it: its right edge stays where it belongs, and nothing moves over the picture. */
  function measure(g) {
    const w = innerWidth - 2 * SIDE, beside = g.w - (SIDE - g.x) - w; // what the picture shows at the right of the sheet
    return live && hang() && beside > 0 && beside < LOOK + 1.5 ? { w, beside } : null;
  }
  /** Where the picture lies now, from the left edge of the sheet. */
  function lay() {
    const map = lies?.[1];
    if (!map || !seen) return;
    if (!live) { map.x = seen.x - sheet.offsetLeft; return; }
    if (!first) return;
    const w = sheet.offsetWidth, less = first.w - w;
    sheet.classList.toggle("hung", less > 1);
    // A wider one grows to the left, once there is no more room at the right.
    map.x = seen.x - SIDE - (less > 1 ? less : less < -1 ? Math.min(0, less + first.beside - Math.min(EDGE, first.beside)) : 0);
  }
  /** Which of the two lies there now. A plate that is out of use has no size and draws nothing. */
  const choose = async () => {
    const on = clear();
    sheet.classList.toggle("clearly", on);
    if (!on || !lies) return;
    const need = Math.max(1, Math.ceil(sheet.querySelectorAll(".cell").length / PLATE));
    while (bare.length < need) bare.push(plate(bare.length));
    bare.forEach((p, i) => { p.host.hidden = i >= need; });
    await Promise.all(bare.slice(0, need).filter((p) => p.laid !== lies).map((p) => { p.laid = lies; return p.glass.show(...lies, options()); }));
    shades();
  };
  dressed.then((d) => { look = d; restyle(); });
  const options = () => {
    const s = look?.settings(), l = look?.look();
    return { want: tone().endsWith("!") ? tone().slice(0, -1) : s?.theme && s.theme !== "auto" ? s.theme : tone(), skin: calm() ? "solid" : s?.skin ?? "glass", dark: l?.dark ?? true };
  };
  const calm = () => matchMedia("(prefers-reduced-transparency: reduce)").matches || matchMedia("(prefers-contrast: more)").matches || matchMedia("(forced-colors: active)").matches;
  // Also while it fades: dress() puts the theme of the settings on <html>, and its ink would flash up on this glass.
  const restyle = () => { if (open || performance.now() - closed < FADE_MS) { tinted(); pane.restyle(options()); if (clear()) for (const p of bare) if (p.laid === lies) p.glass.restyle(options()); shades(); } };
  /** The clear glass has only the tint that white words need, so the upper half of the slider "Liquid Glass" lays a veil on the pieces. */
  const tinted = () => sheet.style.setProperty("--veiled", Math.max(0, (+(document.documentElement.dataset.amount ?? 50) - 50) / 50).toFixed(2));
  // After dress() has put the plain theme on <html>, the glass has the last word.
  for (const e of ["settings-changed", "look-changed"]) on(e, restyle);

  const fit = () => open ? Promise.resolve(call("resize_me", { w: Math.max(first?.w ?? 0, wide()), h: Math.ceil(Math.max(sheet.offsetHeight, height())) })).catch(() => {}) : Promise.resolve();
  new ResizeObserver(fit).observe(sheet);
  sheet.classList.add("away");
  addEventListener("pointerdown", (e) => { if (open && (!sheet.contains(e.target) || (sheet.classList.contains("loose") && !e.target.closest(".cell, .beside"))) && !outside(e)) Promise.resolve(call("close_me")).catch(() => {}); });

  return {
    get open() { return open; },
    /** o: { glass, room } from the app. Fill the sheet first, then call this. */
    async show(o = {}) {
      const mine = ++turn;
      open = true;
      if (o.room) sheet.style.setProperty("--room", o.room + "px");
      const g = seen = o.glass ?? null;
      sheet.classList.remove("hung");
      first = g && measure(g);
      lies = [g ? g.url ?? `${base}/backdrop?v=${g.v}` : null, g && { x: g.x - sheet.offsetLeft, y: g.y - sheet.offsetTop, w: g.w, h: g.h }];
      lay(); tinted(); fit();
      await Promise.all([pane.show(...lies, options()), choose()]);
      if (mine === turn) sheet.classList.remove("away", "blank");
    },
    /** Away at once, without a fade: the next sheet must not begin with the last picture. */
    blank() { sheet.classList.add("away", "blank"); void sheet.offsetWidth; },
    /** Cells came, went or moved: see glass.js. */
    draw() { lay(); choose(); restyle(); }, move: () => clear() ? bare.forEach((p) => p.glass.move()) : pane.move(), fit,
    hide() { ++turn; open = false; closed = performance.now(); sheet.classList.add("away"); },
  };
}

/** Sample browser: the wallpaper itself is what lies behind. */
export function mockGlass(sheet) {
  if (live) return null;
  const c = document.createElement("canvas"), m = 48, w = innerWidth + 2 * m, h = innerHeight + 2 * m;
  return new Promise((done) => {
    const img = new Image();
    img.onload = () => {
      c.width = w; c.height = h;
      const k = Math.max(innerWidth / img.width, innerHeight / img.height), iw = img.width * k, ih = img.height * k;
      const x = c.getContext("2d"), flat = new URLSearchParams(location.search).get("behind");
      x.drawImage(img, (innerWidth - iw) / 2 + m, (innerHeight - ih) / 2 + m, iw, ih);
      if (flat) { x.fillStyle = flat; x.fillRect(0, 0, w, h); document.documentElement.style.background = flat; }
      c.toBlob((b) => done({ url: URL.createObjectURL(b), x: -m, y: -m, w, h }));
    };
    img.onerror = () => done(null);
    img.src = "/__wall.jpg";
  });
}

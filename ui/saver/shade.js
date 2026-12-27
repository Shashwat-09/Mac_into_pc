// The picture keeps its colours and its light. Only where words stand it gets darker, in wide clouds without an edge, and just as much
// as the words need there: measured on the picture itself.
const $ = (id) => document.getElementById(id), W = 192, H = 120;
const TEXT = .155, SIGN = .26, BIG = .185;   // the greatest luminance on which white has 5.1:1, 3.4:1, and on which the glass figures keep some colour
const lin = (v) => (v = Math.min(255, v) / 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4;
const lum = (c, k = 1) => .2126 * lin(c[0] * k) + .7152 * lin(c[1] * k) + .0722 * lin(c[2] * k);
const luma = (c) => .2126 * c[0] + .7152 * c[1] + .0722 * c[2];
const limit = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
/** By how much one colour must be multiplied to be no lighter than `most`. */
function dim(c, most) { if (lum(c) <= most) return 1; let a = .2, b = 1; for (let i = 0; i < 8; i++) { const k = (a + b) / 2; if (lum(c, k) > most) b = k; else a = k; } return a; }
/** The highest of them but for a few single ones. */
const nearly = (l, by = (v) => v) => [...l].sort((a, b) => by(b) - by(a))[Math.floor(l.length * .008)];

// The glass of the figures, as saver.css makes it: more colour, brighter, and white in it.
const glassy = (c) => { const l = luma(c); return c.map((v) => limit((l + (v - l) * 1.6) * 1.55, 0, 255)); };
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t), WHITE = [255, 255, 255];
const against = (a, b) => (lum(a) + .05) / (lum(b) + .05);
/** The least white from `t` on with which `make(t)` stands out from what is behind it. The big figures of the Mac have 2.4 to 3.5:1; ours have 3:1 at their weakest place, and more white than that would make them chalk. */
function enough(t, ratio, back, make) { while (t < .96 && against(make(t), back) < ratio) t += .02; return t; }

/** The picture as W x H samples { c, x, y }, x and y in pixels of the screen, or null when there is nothing to measure. */
function sample(p) {
  const w = p?.naturalWidth || p?.videoWidth || p?.width, h = p?.naturalHeight || p?.videoHeight || p?.height;
  if (!w) return null;
  // A still picture walks: where it is now counts. It covers its frame.
  const f = p.isConnected ? p.getBoundingClientRect() : { left: 0, top: 0, width: innerWidth, height: innerHeight }, q = W / innerWidth, r = H / innerHeight;
  const x = new OffscreenCanvas(W, H).getContext("2d", { willReadFrequently: true }), s = Math.max(f.width / w, f.height / h);
  x.drawImage(p, (f.left + (f.width - w * s) / 2) * q, (f.top + (f.height - h * s) / 2) * r, w * s * q, h * s * r);
  const d = x.getImageData(0, 0, W, H).data, one = (u, v) => { const i = 4 * (v * W + u); return { c: [d[i], d[i + 1], d[i + 2]], x: (u + .5) / q, y: (v + .5) / r, u, v }; };
  const all = (l, t, r, b, step = 1) => { const out = []; for (let v = t; v < b; v += step) for (let u = l; u < r; u += step) out.push(one(u, v)); return out; };
  /** What lies behind an element, and `wide` pixels beside it. */
  const behind = (id, wide = 0) => {
    const e = $(id).getBoundingClientRect();
    if (!e.width) return [];
    const l = limit(Math.floor((e.left - wide) * q) - 1, 0, W - 4), t = limit(Math.floor(e.top * r) - 1, 0, H - 4);
    return all(l, t, Math.max(l + 4, limit(Math.ceil((e.right + wide) * q) + 1, 0, W)), Math.max(t + 4, limit(Math.ceil(e.bottom * r) + 1, 0, H)));
  };
  /** The mean of the samples around one: what is left behind glass. */
  const soft = ({ u, v }, far) => {
    const m = [0, 0, 0]; let n = 0;
    for (let b = Math.max(0, v - far); b <= Math.min(H - 1, v + far); b++) for (let a = Math.max(0, u - far); a <= Math.min(W - 1, u + far); a++) { const i = 4 * (b * W + a); m[0] += d[i]; m[1] += d[i + 1]; m[2] += d[i + 2]; n++; }
    return m.map((k) => k / n);
  };
  return { behind, soft, whole: () => all(1, 1, W, H, 3) };
}

/** A cloud: full in the middle, nothing at its rim, and no step or bend in between that an eye could catch. */
const bell = (r) => r >= 1 ? 0 : (1 - r * r) ** 3;
const MASK = `radial-gradient(closest-side, ${Array.from({ length: 25 }, (_, i) => `rgb(0 0 0 / ${bell(i / 24).toFixed(4)}) ${(i / .24).toFixed(2)}%`).join(", ")})`;
/** bare: 1 for a picture that has nothing to hide them. There they are so wide that they are only a light from the middle. */
function clouds(bare = 0) {
  const w = innerWidth, h = innerHeight, mid = (id) => { const r = $(id).getBoundingClientRect(); return r.width ? r.top + r.height / 2 : 0; };
  const make = (id, x, y, rx, ry) => ({ id, x, y, rx, ry, at: (s) => bell(Math.hypot((s.x - x) / rx, (s.y - y) / ry)) });
  return [{ id: "all", at: () => 1 },
    make("high", w / 2, mid("date") || h * .11, Math.max(w * .84, 600), Math.max(h * .56, 350)),
    make("low", w / 2, mid("foot") || h * .9, Math.max(w * (.5 + .36 * bare), 480), Math.max(h * .42, 330)),
    make("side", w - 60, 6, Math.max(w * .32, 400), Math.max(h * .34, 260))];
}

const DEEP = .4, GREY = [DEEP, DEEP, DEEP];
/** What the picture is multiplied by in a cloud at its darkest. Not grey but deep in the colour that the picture has there, as a
 *  shadow in it would be, or a blue sky would turn grey and sand green. So only what is near the words counts, and light places more
 *  than dark ones, for those are what gets darker. Pale or mixed colours give a pale tone, a picture without colours a grey one. */
function shadow(l, cloud) {
  const m = [1e-6, 1e-6, 1e-6];
  for (const i of l) { const most = Math.max(...i.c), g = cloud.at(i) ** 2 * (most - Math.min(...i.c)) * luma(i.c); for (let n = 0; n < 3; n++) m[n] += i.c[n] * g; }
  const most = Math.max(...m), least = Math.min(...m), had = (most - least) / most, has = Math.min(.62, had * 2.2);
  return m.map((v) => DEEP * (1 - (had ? (most - v) / (most - least) : 0) * has));
}
/** The colour c with so much of the shadow t on it. */
const under = (c, t, a) => c.map((v, i) => v * (1 - a * (1 - t[i])));
/** How much of the shadow it takes until c is no lighter than `most`. */
function takes(c, t, most) { if (lum(c) <= most) return 0; let a = 0, b = 1; for (let i = 0; i < 9; i++) { const k = (a + b) / 2; if (lum(under(c, t, k)) > most) a = k; else b = k; } return b; }

/** Darker at once, lighter only little by little, or the picture would breathe with its lights. `fresh`: a new picture, nothing to keep.
 *  p: what is drawn now, null for the plain dark ground, "?" for one that cannot be read. */
let kept = null, tints = null;
export function shade(p, fresh) {
  let sky = clouds();
  // How much of its shadow each cloud has, and what the picture behind the two sheets is multiplied by.
  let now = p ? [.3, .75, .75, .75] : [0, 0, 0, 0], cards = p ? [.55, .55] : [1, 1], white = p ? .7 : .45, tone = WHITE;
  if (fresh || !tints) tints = sky.map(() => GREY);
  try {
    const s = sample(p);
    if (s) {
      const l = s.whole(), date = s.behind("date", 6), figures = s.behind("figures"), want = (l, most) => l.map((i) => ({ ...i, most }));
      if (fresh || tints[0] === GREY) tints = sky.map((c) => shadow(l, c));
      const words = [[...want(date, TEXT), ...want(figures, BIG)], want(s.behind("foot", 16), TEXT), want(s.behind("signs", 8), $("level").checkVisibility() ? TEXT : SIGN)];
      // A white sheet has nothing in it that hides a cloud: there the whole gets darker too, and the clouds stay faint.
      const light = l.map((i) => luma(i.c)).sort((a, b) => a - b), bare = limit((light[Math.floor(l.length * .1)] - 150) / 70);
      sky = clouds(bare);
      const amount = [], lit = (i) => sky.reduce((c, k, n) => under(c, tints[n], (amount[n] ?? 0) * k.at(i)), i.c);
      amount[0] = Math.max(0, ...words.filter((w) => w.length).map((w) => nearly(w.map((i) => takes(i.c, tints[0], i.most))))) * (.14 + .36 * bare);
      words.forEach((w, n) => { const k = sky[n + 1]; amount[n + 1] = w.length ? limit(nearly(w.map((i) => takes(lit(i), tints[n + 1], i.most) / Math.max(.3, k.at(i))))) : 0; });
      now = amount;
      cards = ["music", "notes"].map((id) => { const d = s.behind(id).map((i) => 1 - dim(lit(i), TEXT)); return d.length ? 1 - nearly(d) : 1; });
      // The glass blurs: between light and dark spots it takes its light from both. So the worst place decides, not the lightest.
      if (figures.length) {
        const pairs = figures.map((i) => { const b = lit(i), g = glassy(lit({ ...i, c: s.soft(i, 3) })); return [against(g, b), b, g]; }).sort((a, b) => a[0] - b[0]);
        const [, back, glass] = pairs[Math.floor(pairs.length * .01)];
        white = enough(.28, 3.4, back, (t) => mix(glass, WHITE, t));
      }
      if (date.length) {
        const seen = date.map(lit), tint = glassy([0, 1, 2].map((i) => seen.reduce((a, c) => a + c[i], 0) / seen.length));
        tone = mix(tint, WHITE, enough(.55, 4.9, nearly(seen, lum), (t) => mix(tint, WHITE, t)));
      }
    }
  } catch (e) { console.warn("shade", e); }
  now = [...now, ...cards.map((k) => 1 - k)];
  if (!fresh && kept) now = now.map((k, i) => k > kept[i] ? k : kept[i] + (k - kept[i]) * .04);
  kept = now;
  document.documentElement.style.setProperty("--slow", fresh ? "250ms" : "1.5s");   // with a new picture at once, else unseen
  sky.forEach((c, i) => {
    const e = $(c.id);
    e.hidden = now[i] < .005;   // even one that dims nothing draws faint rings
    e.style.setProperty("--a", now[i].toFixed(3)); e.style.backgroundColor = `rgb(${tints[i].map((v) => Math.round(v * 255)).join(" ")})`;
    if (c.rx) Object.assign(e.style, { left: `${c.x - c.rx}px`, top: `${c.y - c.ry}px`, width: `${2 * c.rx}px`, height: `${2 * c.ry}px`, webkitMaskImage: MASK, maskImage: MASK });
  });
  $("music").style.setProperty("--b", (1 - now[4]).toFixed(3)); $("notes").style.setProperty("--b", (1 - now[5]).toFixed(3));
  $("glass").style.setProperty("--white", white.toFixed(2)); document.documentElement.style.setProperty("--tone", `rgb(${tone.map(Math.round).join(" ")})`);
}

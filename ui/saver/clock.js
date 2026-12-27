// The date and the big figures of glass.
const $ = (id) => document.getElementById(id), root = document.documentElement;

export function words(d, locale) {
  // The region of Windows. One that is unknown here throws, then the next. The Mac writes it without a comma.
  for (const lang of [locale, navigator.language, "en"].filter(Boolean)) try {
    const s = new Intl.DateTimeFormat(lang, { weekday: "short", day: "numeric", month: "short" }).format(d).replace(/[,،、]\s*/g, " ").trim();
    return s[0].toLocaleUpperCase(lang) + s.slice(1);
  } catch { /* the next one */ }
  return "";
}

const sheet = (w, h) => { const c = document.createElement("canvas"); c.width = w; c.height = h; return [c, c.getContext("2d", { willReadFrequently: true })]; };   // small, and read again: not on the graphics chip
/** The figures once as the mask of the glass, and once as the light on its edge. u: a figure is 86.6 u high. */
function figures(text) {
  const u = innerHeight / 881, k = devicePixelRatio, tall = 86.6 * u, pad = 16 * u, thick = 3.6 * u, wide = 1.085, dot = 17.1 * u;   // a line around the figures makes their corners round
  const px = (tall - thick) / .7275, font = `400 ${px}px ${getComputedStyle($("date")).fontFamily}`, m = sheet(1, 1)[1];
  m.font = font;
  let at = pad;
  const put = [...text].map((c, i, all) => {
    const s = m.measureText(c), colon = c === ":", w = colon ? dot : (s.actualBoundingBoxLeft + s.actualBoundingBoxRight) * wide + thick;
    if (i) at += (colon || all[i - 1] === ":" ? 9.4 : 6) * u;
    const p = { c, colon, x: at, left: s.actualBoundingBoxLeft * wide }; at += w; return p;
  });
  // Odd or even like the screen: then it stands at whole pixels in the middle of it.
  let W = Math.ceil((at + pad) * k); if (W + Math.round(innerWidth * k) & 1) W++;
  const H = Math.ceil((tall + 2 * pad) * k), whole = (v) => Math.round(v * k) / k;
  const [stamp, s] = sheet(W, H);
  s.scale(k, k); s.font = font; s.fillStyle = s.strokeStyle = "#fff"; s.lineJoin = "round";
  for (const p of put) {
    if (p.colon) { for (const y of [.244, .75]) { s.beginPath(); s.ellipse(p.x + dot / 2, pad + tall * y, dot / 2, dot * .54, 0, 0, 7); s.fill(); } continue; }
    s.save(); s.translate(p.x + thick / 2 + p.left, pad + tall - thick / 2); s.scale(wide, 1); s.lineWidth = thick; s.fillText(p.c, 0, 0); s.strokeText(p.c, 0, 0); s.restore();
  }
  const face = $("face"), glass = $("glass"), x = face.getContext("2d"), url = `url(${stamp.toDataURL()})`;
  face.width = W; face.height = H;
  /** What is left of the figures, in one colour, when the same figures, moved and softened, are taken away. */
  const rim = (color, dx, dy, soft, how = "destination-out") => {
    const [c, e] = sheet(W, H), v = u * k;
    e.drawImage(stamp, 0, 0); e.globalCompositeOperation = "source-in"; e.fillStyle = color; e.fillRect(0, 0, W, H);
    e.globalCompositeOperation = how; e.filter = soft ? `blur(${soft * v}px)` : "none"; e.drawImage(stamp, dx * v, dy * v);
    x.drawImage(c, 0, 0);
  };
  // A faint shadow, only outside.
  const [c, y] = sheet(W, H); y.shadowColor = "rgb(0 0 10 / .11)"; y.shadowBlur = 11 * u * k; y.shadowOffsetY = 1.5 * u * k; y.drawImage(stamp, 0, 0); y.shadowColor = "transparent"; y.globalCompositeOperation = "destination-out"; y.drawImage(stamp, 0, 0);
  x.drawImage(c, 0, 0);
  // The light lies on the upper and lower edges, the sides have only a little of it.
  rim("rgb(255 255 255 / .55)", .12, .8, .3); rim("rgb(255 255 255 / .6)", -.12, -.8, .3); rim("rgb(255 255 255 / .22)", .6, 0, .4); rim("rgb(255 255 255 / .22)", -.6, 0, .4);
  for (const e of [face, glass]) Object.assign(e.style, { width: `${W / k}px`, height: `${H / k}px` });
  $("figures").style.margin = `${whole(12.5 * u - pad)}px 0 ${-whole(pad)}px`;
  glass.style.webkitMaskImage = url; glass.style.maskImage = url;
}

let drawn = "";
export function clock(d, h24, locale) {
  const h = d.getHours(), mm = String(d.getMinutes()).padStart(2, "0"), text = `${h24 ? String(h).padStart(2, "0") : h % 12 || 12}:${mm}`, date = words(d, locale);
  let letters = true; try { letters = document.fonts.check("400 100px Inter"); } catch { /* drawn with what there is */ }
  const all = [text, date, innerWidth, innerHeight, devicePixelRatio, letters].join();   // once more when the letters have come
  if (all === drawn) return;
  $("time").textContent = text; $("time").dateTime = `${String(h).padStart(2, "0")}:${mm}`; $("date").textContent = date;
  // Without the glass the plain time stands there.
  try { figures(text); root.classList.remove("plain"); } catch (e) { console.warn("figures", e); root.classList.add("plain"); }
  drawn = all;
}

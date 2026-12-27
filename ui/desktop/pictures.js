// Pictures of the icons: eight at a time, and the old one stays until the new one is there.
const jobs = []; let busy = 0;
const next = () => { while (busy < 8 && jobs.length) { const j = jobs.shift(); if (j.img.want === j.urls) run(j); else j.done(); } };
function run({ img, urls, done }) {
  busy++; let i = 0; const im = new Image(), end = () => { busy--; im.onload = im.onerror = null; done(); next(); };
  im.decoding = "async";
  im.onload = () => { if (img.want === urls) { img.src = im.src; img.parentNode.classList.remove("none"); img.parentNode.classList.toggle("photo", i === 0 && urls.photo); img.parentNode.classList.toggle("page", i === 0 && urls.page); } end(); };
  im.onerror = () => { if (++i < urls.length) im.src = urls[i]; else { if (img.want === urls) { img.removeAttribute("src"); img.parentNode.classList.add("none"); } end(); } };
  im.src = urls[0];
}
/** The first of `urls` that can be shown. Ends when it stands, or when something newer was asked for. */
export function show(img, urls, { photo = false, page = false } = {}) {
  const same = img.want && img.want.join("\n") === urls.join("\n"); if (same) return Promise.resolve();
  Object.assign(urls, { photo, page }); img.want = urls;
  return new Promise((done) => { jobs.push({ img, urls, done }); next(); });
}

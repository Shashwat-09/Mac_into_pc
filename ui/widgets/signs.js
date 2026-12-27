// One line drawing for each kind of widget, on a field of 24. Our own strokes; the colour is that of the words around it.
const NS = "http://www.w3.org/2000/svg", dot = (x, y, r = 1.1) => `<circle cx="${x}" cy="${y}" r="${r}" fill="currentColor" stroke="none"/>`;
const LINES = {
  all: '<rect x="3.500" y="3.500" width="7.200" height="7.200" rx="2.200"/><rect x="13.300" y="3.500" width="7.200" height="7.200" rx="2.200"/><rect x="3.500" y="13.300" width="17" height="7.200" rx="2.200"/>',
  batteries: '<rect x="2.200" y="7.200" width="17" height="9.600" rx="3"/><path d="M21.700 10.600v2.800"/><rect x="5" y="10" width="7.600" height="4" rx="1.200" fill="currentColor" stroke="none"/>',
  calendar: `<rect x="3.500" y="4.500" width="17" height="16" rx="3.600"/><path d="M3.700 9.600h16.600M8.200 2.700v3.400M15.800 2.700v3.400"/>${dot(8, 13.2)}${dot(12, 13.2)}${dot(16, 13.2)}${dot(8, 16.9)}${dot(12, 16.9)}`,
  clock: '<circle cx="12" cy="12" r="8.900"/><path d="M12 6.800V12l3.500 2.200"/>',
  world: '<circle cx="12" cy="12" r="8.900"/><ellipse cx="12" cy="12" rx="3.900" ry="8.900"/><path d="M3.300 12h17.400"/>',
  events: '<path d="M20.500 10.300V8.100a3.600 3.600 0 0 0-3.600-3.600H7.100a3.600 3.600 0 0 0-3.600 3.600v8.800a3.600 3.600 0 0 0 3.600 3.600h2.500M3.700 9.600h9.800M8.200 2.700v3.400M15.800 2.700v3.400"/><circle cx="16.600" cy="16.700" r="4.700"/><path d="M16.600 14.300v2.500l1.700 1.100"/>',
  files: '<path d="M9.200 2.900h5.200l5.400 5.400v7.400a2.600 2.600 0 0 1-2.600 2.600h-8a2.600 2.600 0 0 1-2.600-2.600V5.500a2.600 2.600 0 0 1 2.600-2.600z"/><path d="M14.200 3.100v3.300a2.100 2.100 0 0 0 2.100 2.100h3.300M3.300 8v9.900a3.300 3.300 0 0 0 3.300 3.300h7.800"/>',
  rates: '<circle cx="12" cy="12" r="3.900"/><path d="M12 10.700v2.600M3.700 9A8.900 8.900 0 0 1 19.400 7M19.800 3.200V7.100h-3.900M20.300 15A8.900 8.900 0 0 1 4.600 17M4.200 20.800V16.900h3.900"/>',
  screen: '<path d="M6.300 3.200h11.400M6.300 20.800h11.400M7.700 3.400v2.900c0 2.700 4.300 3.900 4.300 5.700s-4.300 3-4.300 5.700v2.900M16.300 3.400v2.900c0 2.700-4.300 3.900-4.300 5.700s4.300 3 4.300 5.700v2.900M10.200 17.700h3.600"/>',
  shortcuts: '<rect x="8.700" y="8.700" width="12" height="12" rx="3.700"/><path d="M5.900 15.200a3.300 3.300 0 0 1-2.600-3.200V6.700a3.400 3.400 0 0 1 3.400-3.400H12a3.300 3.300 0 0 1 3.200 2.600"/>',
  music: '<path d="M9.200 17.400V6.600L19.300 4.300v10.900M9.200 9.900l10.100-2.300"/><ellipse cx="6.700" cy="17.500" rx="2.600" ry="2.200"/><ellipse cx="16.800" cy="15.300" rx="2.600" ry="2.200"/>',
  notes: '<path d="M6.500 3.500h11a3 3 0 0 1 3 3v7.300l-6.700 6.700H6.500a3 3 0 0 1-3-3v-11a3 3 0 0 1 3-3z"/><path d="M20.300 13.800h-4.200a2.300 2.300 0 0 0-2.300 2.300v4.200M7.600 8.300h8.800M7.600 12h4.600"/>',
  photos: '<rect x="2.700" y="4.700" width="18.600" height="14.600" rx="3.400"/><circle cx="8" cy="9.500" r="1.600"/><path d="M3.200 17.200l4.900-4.300 3.500 3 4.300-4.500 5.100 5.200"/>',
  reminders: `<circle cx="5.200" cy="6" r="2.100"/><circle cx="5.200" cy="12" r="2.100"/><circle cx="5.200" cy="18" r="2.100"/>${dot(5.2, 6, 1)}<path d="M10.700 6h9.800M10.700 12h9.800M10.700 18h6.400"/>`,
  slots: '<rect x="2.200" y="4.800" width="10.600" height="6.200" rx="1.700"/><rect x="4.700" y="13.300" width="8.100" height="6" rx="1.700"/><rect x="15.200" y="6" width="6.600" height="12.600" rx="1.700"/>',
  list: `${dot(5, 6.7, 1.5)}${dot(5, 12, 1.5)}${dot(5, 17.3, 1.5)}<path d="M9.400 6.700h10.600M9.400 12h10.600M9.400 17.300h10.600"/>`,
  system: '<path d="M2.600 12.800h4.200l2.700-7.300 4.400 13 2.800-8.300 1.300 2.600h3.400"/>',
  record: `<circle cx="11" cy="13" r="8.300"/><circle cx="11" cy="13" r="2.700"/>${dot(11, 13, .9)}<path d="M20.600 3.400v6.300l-3.700 4.400"/>`,
  moon: '<path d="M20.300 14.500A8.700 8.700 0 1 1 9.900 3.600a6.900 6.900 0 0 0 10.400 10.900z"/>',
  daylight: '<path d="M2.600 17.500h18.800M5 17.500a7 7 0 0 1 14 0M12 3.200v2.700M3.600 8.300l2.100 1.700M20.400 8.300l-2.100 1.700M7.500 20.800h9"/>',
  flip: '<rect x="2.700" y="4.700" width="8.300" height="14.600" rx="2.400"/><rect x="13" y="4.700" width="8.300" height="14.600" rx="2.400"/><path d="M2.700 12h8.300M13 12h8.300"/>',
  year: `${[5, 9.7, 14.3, 19].flatMap((y, j) => [5, 9.7, 14.3, 19].map((x, i) => dot(x, y, j * 4 + i < 10 ? 1.7 : .8))).join("")}`,
  instant: '<rect x="4" y="3" width="16" height="18" rx="2.200"/><rect x="6.700" y="5.700" width="10.600" height="9.600" rx="1"/>',
  words: '<path d="M4 17.500V12a5.500 5.500 0 0 1 4.700-5.400M4 12.500h5v5H4M13.500 17.500V12a5.500 5.500 0 0 1 4.700-5.400M13.500 12.500h5v5h-5"/>',
  date: '<rect x="3.500" y="3.500" width="17" height="17" rx="3.600"/><path d="M8 9.200a1.900 1.900 0 1 1 3.300 1.300L8 14.800h3.700M14.200 8.700l1.800-1.400v7.500"/>',
  water: '<path d="M5.700 3.500h12.600l-1.500 15a2.300 2.300 0 0 1-2.300 2H9.500a2.300 2.300 0 0 1-2.300-2zM6.400 10.500c1.900-1.300 3.700-1.300 5.600 0s3.700 1.300 5.500 0"/>',
  weather: '<path d="M7.600 20h8.700a3.700 3.700 0 0 0 .6-7.350 5.500 5.500 0 0 0-10.500-1.100A4.300 4.300 0 0 0 7.600 20z"/><path d="M14.200 6.500a3.500 3.500 0 0 1 5.100 4.700M16.700 2.300v.9M21.800 4.300l-.7.700M22.600 9.100h-.9M11.900 4.300l.6.600"/>',
};
/** sign("clock", 16) -> svg. A kind without a drawing gets the one that stands for all widgets. */
export function sign(kind, size = 16) {
  const doc = new DOMParser().parseFromString(`<svg xmlns="${NS}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${Object.hasOwn(LINES, kind) ? LINES[kind] : LINES.all}</svg>`, "image/svg+xml");
  const s = document.importNode(doc.documentElement, true); s.setAttribute("width", size); s.setAttribute("height", size); s.classList.add("w-sign"); return s;
}

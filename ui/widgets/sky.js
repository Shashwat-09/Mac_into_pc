// The sky in the weather widget: small filled signs in their own colours. Our own drawings on a field of 24.
// Code = WMO weather code, day = the sun is up. The line drawings of weather-icons.js stay for panels and menus.
const NS = "http://www.w3.org/2000/svg", SUN = "#ffd429", RAIN = "#a5dcff";
const ray = (x, y, from, to) => Array.from({ length: 8 }, (_, i) => { const a = i * Math.PI / 4, s = Math.sin(a), c = Math.cos(a); return `M${(x + from * s).toFixed(2)} ${(y - from * c).toFixed(2)}L${(x + to * s).toFixed(2)} ${(y - to * c).toFixed(2)}`; }).join("");
const sun = (x, y, r) => [["circle", { cx: x, cy: y, r, fill: SUN }], ["path", { d: ray(x, y, r * 1.62, r * 2.14), stroke: SUN, "stroke-width": r * .4, "stroke-linecap": "round" }]];
const moon = (d) => [["path", { d, fill: "#fff" }]];
const CLOUD = "M7.100 19.500a4.600 4.600 0 0 1-.7-9.140 6.100 6.100 0 0 1 11.700-1.300 5.250 5.250 0 0 1-.6 10.440z", HIGH = "M7.100 15.500a4.300 4.300 0 0 1-.6-8.550 5.900 5.900 0 0 1 11.300-1.200 4.900 4.900 0 0 1-.5 9.750z", LOW = "M7.300 20.500a4.100 4.100 0 0 1-.6-8.150 5.500 5.500 0 0 1 10.550-1.150 4.700 4.700 0 0 1-.5 9.300z";
const cloud = (d) => [["path", { d, fill: "#fff" }]], lines = (d, stroke) => [["path", { d, stroke, "stroke-width": 1.900, "stroke-linecap": "round" }]];
const SKY = {
  sun: sun(12, 12, 4.700),
  moon: [...moon("M18.800 15.300A8 8 0 1 1 9.900 4.300a6.900 6.900 0 0 0 8.900 11z"), ["path", { d: "M17.200 3.800l.85 2.150 2.150.85-2.150.85-.85 2.150-.85-2.150-2.150-.85 2.150-.85zM21 9.800l.5 1.200 1.200.5-1.200.5-.5 1.200-.5-1.200-1.200-.5 1.200-.5z", fill: "#fff" }]],
  sunCloud: [...sun(16.200, 8, 3.400), ...cloud(LOW)],
  moonCloud: [["path", { d: "M21.800 11.300a5.400 5.400 0 1 1-6-7.500 4.700 4.700 0 0 0 6 7.500z", fill: "#dfe4ff" }], ...cloud(LOW)],
  cloud: cloud(CLOUD),
  fog: [...cloud(HIGH), ...lines("M5 18.700h11M8.500 22h10.500", "rgb(255 255 255 / .85)")],
  rain: [...cloud(HIGH), ...lines("M8.300 18.400l-1 3M12.700 18.400l-1 3M17.100 18.400l-1 3", RAIN)],
  snow: [...cloud(HIGH), ...lines("M7.500 18.600h.01M12 18.600h.01M16.500 18.600h.01M9.750 21.900h.01M14.250 21.900h.01", "#fff")],
  storm: [...cloud(HIGH), ["path", { d: "M13.300 12.800l-4.200 5.500h2.900l-1.100 4.700 4.400-5.900h-2.900z", fill: SUN, stroke: "#5b6b80", "stroke-width": .7 }]],
};
const shape = (code, day) => code <= 1 ? (day ? "sun" : "moon") : code === 2 ? (day ? "sunCloud" : "moonCloud") : code === 45 || code === 48 ? "fog"
  : code >= 95 ? "storm" : (code >= 71 && code <= 77) || code === 85 || code === 86 ? "snow" : code >= 51 ? "rain" : "cloud";
export function skySign(code, day = true, size = 18) {
  const make = (tag, props, ...kids) => { const n = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); n.append(...kids); return n; };
  return make("svg", { class: "wx", width: size, height: size, viewBox: "0 0 24 24", fill: "none", "aria-hidden": "true" }, ...SKY[shape(code, day)].map(([tag, props]) => make(tag, props)));
}

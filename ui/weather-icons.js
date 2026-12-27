// Our own weather line icons, as heavy as the icon font: 24 px grid, stroke 1.5. Code = WMO weather code, day = the sun is up.
const CLOUD = "M7.5 15a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 16.5 15Z", LOW = "M9.5 20a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 18.5 20Z";
const SHAPES = {
  sun: "M12 7.75a4.25 4.25 0 1 0 0 8.5 4.25 4.25 0 0 0 0-8.5ZM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.28 5.28 6.7 6.7M17.3 17.3l1.42 1.42M5.28 18.72 6.7 17.3M17.3 6.7l1.42-1.42",
  moon: "M20 14.2A8.2 8.2 0 1 1 9.8 4 7.6 7.6 0 0 0 20 14.2Z",
  sunCloud: LOW + "M5.6 11.1a3.6 3.6 0 1 1 5.6-4.1M8 1.6v1.2M1.6 8h1.2M3.5 3.5l.85.85M12.5 3.5l-.85.85",
  moonCloud: LOW + "M4.9 11.6A5.3 5.3 0 0 1 7.2 2.4 5 5 0 0 0 9.6 7.6",
  cloud: "M7 18.5a4 4 0 0 1-.5-7.97 5.5 5.5 0 0 1 10.6-1.5A4.75 4.75 0 0 1 17 18.5Z",
  fog: CLOUD + "M4 18.25h12M8 21.5h12",
  rain: CLOUD + "M8.5 18l-1 3M12.5 18l-1 3M16.5 18l-1 3",
  snow: CLOUD + "M8 18.5h.01M12 18.5h.01M16 18.5h.01M10 21.5h.01M14 21.5h.01",
  storm: CLOUD + "M12.75 12.5 10 17.25h4L11.25 22",
};
const shape = (code, day) => code <= 1 ? (day ? "sun" : "moon") : code === 2 ? (day ? "sunCloud" : "moonCloud") : code === 45 || code === 48 ? "fog"
  : code >= 95 ? "storm" : (code >= 71 && code <= 77) || code === 85 || code === 86 ? "snow" : code >= 51 ? "rain" : "cloud";

export function weatherIcon(code, day = true, size = 16) {
  const make = (tag, props) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(props)) n.setAttribute(k, v); return n; };
  const svg = make("svg", { class: "wx", width: size, height: size, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": 1.5, "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" });
  svg.append(make("path", { d: SHAPES[shape(code, day)] }));
  return svg;
}

const NAMES = {
  2: "Partly cloudy", 3: "Cloudy", 45: "Fog", 48: "Freezing fog", 51: "Light drizzle", 53: "Drizzle", 55: "Heavy drizzle", 56: "Freezing drizzle", 57: "Freezing drizzle",
  61: "Light rain", 63: "Rain", 65: "Heavy rain", 66: "Freezing rain", 67: "Freezing rain", 71: "Light snow", 73: "Snow", 75: "Heavy snow", 77: "Snow grains",
  80: "Light showers", 81: "Showers", 82: "Heavy showers", 85: "Snow showers", 86: "Heavy snow showers", 95: "Thunderstorm", 96: "Thunderstorm with hail", 99: "Thunderstorm with hail",
};
export const weatherName = (code, day = true) => code === 0 ? (day ? "Sunny" : "Clear") : code === 1 ? (day ? "Mostly sunny" : "Mostly clear") : NAMES[code] ?? "Unknown";

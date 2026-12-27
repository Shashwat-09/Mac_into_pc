import { dress } from "./bridge.js"; import { I, battery, glyph } from "./icons.js";
await dress();
const d = document.createElement("div"); d.style.cssText = "display:grid;grid-template-columns:repeat(11,1fr);gap:10px;padding:14px;margin:12px;background:var(--panel);border-radius:10px";
for (const [k, v] of [...Object.entries(I), ["bat 64", battery(64)], ["chg 64", battery(64, true)]]) { const c = document.createElement("div"); c.style.textAlign = "center"; const i = document.createElement("i"); i.className = "ic"; i.style.fontSize = "24px"; i.textContent = glyph(v); const t = document.createElement("div"); t.textContent = k; c.append(i, t); d.append(c); }
document.body.append(d);

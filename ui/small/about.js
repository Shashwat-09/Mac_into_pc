// About This PC: what it is and what is in it. The facts come from `pc_facts` in app/src/menus.rs; no serial number.
import { live, samples } from "../bridge.js";

export const title = "", width = 280, css = true;
const el = (tag, cls, text) => { const n = document.createElement(tag); if (cls) n.className = cls; if (text != null) n.textContent = text; return n; };
if (!live) samples.pc_facts ??= () => ({ name: "Studio Book 14", maker: "Example", laptop: !new URLSearchParams(location.search).has("desk"), chip: "Intel Core i7-1360P", memory: "16 GB", disk: "Local Disk (C:)", windows: "Windows 11 Home", version: "25H2 (26200)", mac_into_pc: "1.0.0" });

export async function show(page, _arg, { call }) {
  document.title = "About This PC";
  const f = await call("pc_facts").catch(() => null);
  if (!f) throw "Windows did not say what is in this PC. Close this window and try again.";
  const oops = el("p", "oops"); oops.setAttribute("role", "alert");
  const open = (label, cls, target) => {
    const b = el("button", cls, label); b.type = "button";
    b.addEventListener("click", async () => { oops.textContent = ""; try { await call("launch", { target }); } catch { oops.textContent = "That could not be opened. Try again."; } });
    return b;
  };
  const table = el("dl"), edition = f.windows.replace(/^Windows /, "");
  for (const [what, value] of [["Chip", f.chip], ["Memory", f.memory], ["Startup disk", f.disk], ["Windows", edition], ["Version", f.version]]) if (value) table.append(el("dt", "", what), el("dd", "", value));
  const name = el("h2", f.name.length > 18 ? "long" : "", f.name), pic = el("div", "pc" + (f.laptop ? "" : " desk"));
  const foot = el("div", "foot");
  foot.append(open("About Windows", "link", "winver.exe"), el("span", "", `Mac_into_pc ${f.mac_into_pc}`), el("span", "", "Not made by Apple or Microsoft."));
  page.replaceChildren(pic, name, table, open("More Info\u2026", "btn", "ms-settings:about"), oops, foot);
}

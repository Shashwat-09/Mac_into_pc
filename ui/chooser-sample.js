// Sample answers for the panel without Tauri, on the disk of finder/sample.js. ?kind=open|save|folder ?many ?title= ?name= ?types=none|one ?more ?unfolded ?hides (endings are hidden) ?v=icons|list|columns
import { samples } from "./bridge.js";
export { sampleIcon, samplePicture } from "./finder/sample.js";
import { HOME } from "./finder/sample.js";

const P = new URLSearchParams(location.search), kind = P.get("kind") ?? "open";
const had = {}; if (P.has("unfolded")) had.unfolded = true; if (P.get("v")) had.view = P.get("v"); if (P.get("w")) had.w = +P.get("w"); if (P.get("h")) had.h = +P.get("h");
had.recent = [HOME + "\\Downloads\\Invoices", HOME + "\\Downloads\\Drawings\\Ground floor", "D:\\Film projects"];
if (!P.has("raw")) localStorage.setItem("chooser", JSON.stringify(had));
const types = { none: [], one: ["Text files (*.txt)"], ends: ["PNG (*.png)", "JPEG (*.jpg;*.jpeg)", "PDF document (*.pdf)"] }[P.get("types")] ?? ["Pictures (*.png;*.jpg;*.jpeg)", "Text files (*.txt)", "All files (*.*)"];
const said = (name, answer) => { samples[name] = async (a) => { (window.__calls ??= []).push([name, a]); const no = window.__fail?.(name, a); if (no) throw no; return answer(a); }; };
said("chooser_start", () => ({ kind, title: P.get("title") ?? { open: "Open", save: "Save As", folder: "Select Folder" }[kind], button: P.get("ok") ?? { open: "Open", save: "Save", folder: "Select Folder" }[kind], types: kind === "folder" ? [] : types, at: +(P.get("at") ?? 0), name: P.get("name") ?? (kind === "save" ? "Site plan, revision D.png" : ""), folder: P.has("nofolder") ? null : P.get("path") ?? HOME + "\\Downloads", hides: P.has("hides"), several: P.has("many"), more: P.has("more"), program: "word.exe" }));
said("chooser_shape", ({ w, h, below }) => { const b = document.body.style; b.width = w + 72 + "px"; b.height = h + 76 + below + "px"; b.position = "absolute"; b.left = `calc(50% - ${w / 2 + 36}px)`; b.top = "20px"; });
said("chooser_type", ({ at, name }) => P.has("hides") ? (name ?? P.get("name") ?? "x").replace(/\.(png|jpe?g|txt|pdf|csv)$/i, "") : (name ?? P.get("name") ?? "Site plan, revision D.png").replace(/\.[^.]+$/, "") + (/\*(\.\w+)/.exec(types[at])?.[1] ?? ""));
for (const c of ["chooser_drawn", "chooser_answer", "chooser_keep", "chooser_cancel", "chooser_windows"]) said(c, () => null);

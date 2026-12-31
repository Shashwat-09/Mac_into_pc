// Sample answers for the settings window in a browser. ?account=long|none shows a long name or none, ?page= opens a page.
import { samples } from "../bridge.js";

const P = new URLSearchParams(location.search), who = P.get("account");
const face = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96" fill="#a9dfa0"/><circle cx="48" cy="40" r="17" fill="#3c6e50"/><path d="M14 96c2-24 16-34 34-34s32 10 34 34z" fill="#3c6e50"/></svg>');
samples.account = () => who === "none" ? { name: "", picture: null, version: "0.3.1" } : { name: who === "long" ? "Samantha Featherstonehaugh-Montgomery" : "Sam", picture: P.has("letter") ? null : face, version: "0.3.1" };
samples.settings_page = () => { const page = P.get("page"); samples.settings_page = () => null; return page; };
samples.lock_begin = () => null;
samples.settings_zoom = () => null;
if (P.has("silent")) samples.sound_outputs = () => [];

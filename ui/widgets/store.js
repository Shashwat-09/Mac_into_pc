// The list of widgets and the reminders, as the app keeps them (app/src/widgets.rs). Every change is one small wish, so that the
// desktop and Notification Center never write over each other.
import { live, call, on } from "../bridge.js";
import { data } from "./kit.js";
if (!live) await import("./sample.js");

let items = []; const ears = new Set();
const take = (s) => { if (!s) return; if (s.items) { items = s.items; for (const f of [...ears]) f(items); } };
/** All widgets of a place, "desk" or "side" (there in their order). */
export const list = (place) => items.filter((i) => i.place === place);
export const get = (id) => items.find((i) => i.id === id);
export const changed = (fn) => { ears.add(fn); return () => ears.delete(fn); };
let follows = false;   // load() may be tried again after a failure
/** Reads the list once and follows it. Gives { items, reminders, others: rects of other desktop gadgets in css px }. */
export async function load() { if (!follows) { follows = true; on("widgets-changed", take); } const s = await call("widgets_get"); take(s); data.reminders = s.reminders ?? []; return s; }
const wish = (args) => call("widgets_do", args).then((s) => { take(s); return s; });
/** New or changed. Without an id it is new and gets one; the answer is the item. */
export const save = async (item) => { const s = await wish({ what: "put", item: { id: "", opt: {}, x: 0, y: 0, ...item } }); return s.items.find((i) => i.id === s.id); };
export const remove = (id) => wish({ what: "remove", id });
/** All widgets of one place in a new order. */
export const order = (ids) => wish({ what: "order", ids });
/** { id: "" for a new one, text, done: 0 or the unix time } */
export const remind = (reminder) => call("widgets_do", { what: "remind", reminder });
export const forget = (id) => call("widgets_do", { what: "forget", id });

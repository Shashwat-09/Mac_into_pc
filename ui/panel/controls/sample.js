// Sample answers for the Control Center in a browser: see bridge.js.
import { emitMock, samples } from "../../bridge.js";
const P = new URLSearchParams(location.search);
samples.widget_devices ??= () => P.has("nodevices") ? [] : [{ name: "WH-1000XM4", kind: "headphones", percent: 80 }, { name: "MX Master 3S", kind: "mouse", percent: 45 }];

// ?dnd: Do Not Disturb is on. ?dnd=no: Windows refuses to switch it.
let quiet = P.has("dnd") && P.get("dnd") !== "no";
samples.dnd_get ??= () => quiet;
samples.dnd_set ??= ({ on }) => { if (P.get("dnd") === "no") throw "Windows did not switch Do Not Disturb."; quiet = on; emitMock("dnd-changed", on); return on; };

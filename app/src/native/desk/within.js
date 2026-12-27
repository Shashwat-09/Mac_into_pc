// What the old page does for one widget (`how.id`): write into it (`how.write`, with what was typed already) or open its options. It says when nobody writes
// or chooses there any more.
((how) => {
  const field = "input, textarea, select, [contenteditable]", from = Date.now(); let begun = false, was = false, calm = 0;
  const put = (f, text) => { for (const part of text.split(/(\n)/)) {
    if (part === "\n" && f.tagName !== "TEXTAREA") f.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    else if (part) document.execCommand("insertText", false, part);
  } };
  const begin = (box) => {
    begun = true; const early = window.__typedEarly?.take() ?? "";
    if (how.write) {
      const f = box.querySelector(field); if (!f) return;
      if (!f.offsetParent) box.querySelector("button[aria-label='New Reminder']")?.click();   // the line of a small list is not there before
      f.focus(); try { f.setSelectionRange(f.value.length, f.value.length); } catch { /* no field for text */ }
      return put(f, how.typed + early);
    }
    const r = box.getBoundingClientRect(); box.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2, clientX: r.x + 24, clientY: r.y + 24 }));
    [...document.querySelectorAll(".pop-menu:not(.away) .row")].find((x) => x.item?.label.startsWith("Edit \u201c"))?.click();
  };
  const busy = () => document.documentElement.classList.contains("editing") || document.activeElement?.closest?.(field) || document.querySelector(".w-opts, .pop-menu:not(.away)");
  const look = () => {
    // The widgets come a moment after the page.
    if (!begun) { const box = [...document.querySelectorAll("#widgets .d-box")].find((b) => b.card?.id === how.id); if (box) begin(box); }
    if (busy()) { was = true; calm = 0; } else calm++;
    if (was ? calm > 8 : Date.now() - from > 5000) { clearInterval(t); window.__TAURI__?.core.invoke("desktop_menu", { what: "done" }).catch(() => {}); }
  };
  const t = setInterval(look, 120); look();
})

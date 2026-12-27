// Runs before everything else in the old page while it is over our own desktop. Its icons do not hear the keys there: the person came to write into a
// widget or to edit them, and the field gets the keys only a moment later. What is typed until then waits in `typed`.
(() => {
  const typed = []; let waits = true;
  window.__typedEarly = { take() { waits = false; return typed.splice(0).join(""); } };
  addEventListener("keydown", (e) => {
    if (document.documentElement?.classList.contains("editing") || e.target?.closest?.("input, textarea, select, [contenteditable], #widgets, #options, .w-opts, .pop-menu, [role=dialog]")) return;
    e.preventDefault(); e.stopImmediatePropagation();
    if (!waits || e.isComposing || ((e.ctrlKey || e.altKey || e.metaKey) && !e.getModifierState?.("AltGraph"))) return;
    if (e.key === "Backspace") typed.pop(); else if (e.key === "Enter") typed.push("\n"); else if (e.key.length === 1) typed.push(e.key);
  }, true);
})();

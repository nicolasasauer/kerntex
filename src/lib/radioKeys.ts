/**
 * Arrow keys for a `role="radiogroup"` built from buttons: the group is one Tab stop
 * (the checked option has tabindex 0, the others -1) and the arrows, Home and End
 * move and select, like native radio buttons (WAI-ARIA Authoring Practices).
 * Use as `onkeydown={radioKeys}` on the group element.
 */
export function radioKeys(e: KeyboardEvent) {
  const next = e.key === "ArrowRight" || e.key === "ArrowDown";
  const prev = e.key === "ArrowLeft" || e.key === "ArrowUp";
  if (!next && !prev && e.key !== "Home" && e.key !== "End") return;
  const items = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role="radio"]:not(:disabled)')];
  const i = items.indexOf(document.activeElement as HTMLElement);
  if (i < 0 || items.length === 0) return;
  e.preventDefault();
  const n = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 : (i + (next ? 1 : -1) + items.length) % items.length;
  items[n].focus();
  items[n].click();
}

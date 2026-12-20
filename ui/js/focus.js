// Shared focus helpers for menus, dialogs and the subpage.

const FOCUSABLE = [
  "a[href]",
  "area[href]",
  "button:not([disabled])",
  'input:not([disabled]):not([type="hidden"])',
  "select:not([disabled])",
  "textarea:not([disabled])",
  "iframe",
  "object",
  "embed",
  "[contenteditable]",
  "[tabindex]",
].join(",");

/** Elements inside `container` that can currently receive keyboard focus. */
export function focusableIn(container) {
  if (!container) return [];
  return [...container.querySelectorAll(FOCUSABLE)].filter((node) => {
    if (node.disabled || node.hidden) return false;
    if (node.tabIndex < 0) return false;
    if (node.closest("[hidden]") || node.closest('[aria-hidden="true"]')) return false;
    const style = window.getComputedStyle(node);
    return style.display !== "none" && style.visibility !== "hidden";
  });
}

/** Keep Tab and Shift+Tab cycling inside `container`; returns true when handled. */
export function trapTab(event, container) {
  if (event.key !== "Tab") return false;
  const focusables = focusableIn(container);
  if (!focusables.length) {
    event.preventDefault();
    return true;
  }
  const index = focusables.indexOf(document.activeElement);
  let next;
  if (event.shiftKey) {
    next = index <= 0 ? focusables[focusables.length - 1] : focusables[index - 1];
  } else {
    next = index < 0 || index >= focusables.length - 1 ? focusables[0] : focusables[index + 1];
  }
  event.preventDefault();
  next.focus();
  return true;
}

/** Move focus back to `target` when it is still in the document. */
export function restoreFocus(target) {
  if (!target || typeof target.focus !== "function" || !target.isConnected) return false;
  target.focus();
  return true;
}

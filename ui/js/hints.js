// `title` is dead on touch: Android never shows it, and a tap would toggle the switch the hint sits inside.

const bubble = document.createElement("div");
bubble.className = "hint-bubble";
bubble.hidden = true;
document.body.append(bubble);

let anchor = null;
let hintSeq = 0;
const descriptions = new WeakMap();

function labelFor(hint) {
  return (
    hint.getAttribute("title") ||
    hint.dataset.hint ||
    hint.getAttribute("aria-label") ||
    hint.textContent.trim()
  );
}

// A hint inside a button or label cannot be a second focusable button: expose
// its text as the control's description instead and keep the "i" out of the name.
function nestedControl(hint) {
  const button = hint.closest("button, a");
  if (button) return button;
  const label = hint.closest("label");
  if (!label) return null;
  return (
    label.control ||
    label.querySelector("input, select, textarea, button") ||
    label
  );
}

function isNested(hint) {
  return Boolean(hint.closest("button, a, label"));
}

function descriptionFor(hint, control) {
  let desc = descriptions.get(hint);
  if (!desc) {
    desc = document.createElement("span");
    desc.className = "sr-only";
    hintSeq += 1;
    desc.id = `hint-desc-${hintSeq}`;
    descriptions.set(hint, desc);
  }
  const host =
    control.closest("label")?.parentElement ||
    control.parentElement ||
    document.body;
  if (desc.parentElement !== host) host.append(desc);
  return desc;
}

function syncHint(hint) {
  if (!hint || hint.nodeType !== 1 || !hint.matches?.(".hint")) return;
  const label = labelFor(hint);
  const control = nestedControl(hint);
  if (control) {
    if (hint.hasAttribute("role")) hint.removeAttribute("role");
    if (hint.hasAttribute("tabindex")) hint.removeAttribute("tabindex");
    hint.removeAttribute("aria-label");
    hint.setAttribute("aria-hidden", "true");
    const desc = descriptionFor(hint, control);
    if (desc.textContent !== label) desc.textContent = label;
    const ids = new Set(
      (control.getAttribute("aria-describedby") || "").split(/\s+/).filter(Boolean),
    );
    if (!ids.has(desc.id)) {
      ids.add(desc.id);
      control.setAttribute("aria-describedby", [...ids].join(" "));
    }
    return;
  }
  hint.removeAttribute("aria-hidden");
  if (hint.getAttribute("role") !== "button") hint.setAttribute("role", "button");
  if (!hint.hasAttribute("tabindex")) hint.setAttribute("tabindex", "0");
  if (label && hint.getAttribute("aria-label") !== label) {
    hint.setAttribute("aria-label", label);
  }
}

function enhanceAll(scope = document) {
  if (scope.matches?.(".hint")) syncHint(scope);
  for (const hint of scope.querySelectorAll?.(".hint") ?? []) syncHint(hint);
}

function hide() {
  if (anchor) {
    const hint = anchor;
    anchor = null;
    hint.setAttribute("title", hint.dataset.hint ?? "");
    delete hint.dataset.hint;
    syncHint(hint);
  }
  bubble.hidden = true;
}

function show(hint) {
  syncHint(hint);
  const text = hint.getAttribute("title");
  if (!text) return;
  // Drop the title, or it pops up over the bubble on desktop hover.
  hint.dataset.hint = text;
  hint.removeAttribute("title");
  if (isNested(hint)) {
    const desc = descriptionFor(hint, nestedControl(hint));
    desc.textContent = text;
  } else {
    hint.setAttribute("aria-label", text);
  }

  bubble.textContent = text;
  bubble.hidden = false;

  const mark = hint.getBoundingClientRect();
  const size = bubble.getBoundingClientRect();
  const left = Math.min(
    Math.max(8, mark.left + mark.width / 2 - size.width / 2),
    window.innerWidth - size.width - 8,
  );
  const above = mark.top - size.height - 8;
  bubble.style.left = `${left}px`;
  bubble.style.top = `${above >= 8 ? above : mark.bottom + 8}px`;
  anchor = hint;
}

// Capture: the label default action toggles the switch before the click reaches us.
document.addEventListener(
  "click",
  (event) => {
    const hint = event.target.closest?.(".hint");
    if (hint) {
      event.preventDefault();
      event.stopPropagation();
      const same = anchor === hint;
      hide();
      if (!same) show(hint);
      return;
    }
    if (!bubble.hidden) hide();
  },
  true,
);

// Keyboard activation should toggle the bubble, not the parent label or button.
document.addEventListener(
  "keydown",
  (event) => {
    const hint = event.target.closest?.(".hint");
    if (!hint || isNested(hint)) return;
    if (event.key === "Enter" || event.key === " " || event.key === "Spacebar") {
      event.preventDefault();
      event.stopPropagation();
      const same = anchor === hint;
      hide();
      if (!same) show(hint);
      return;
    }
    if (event.key === "Escape" && !bubble.hidden) {
      event.preventDefault();
      event.stopPropagation();
      hide();
    }
  },
  true,
);

document.addEventListener(
  "keyup",
  (event) => {
    const hint = event.target.closest?.(".hint");
    if (!hint || isNested(hint)) return;
    if (event.key === "Enter" || event.key === " " || event.key === "Spacebar") {
      event.preventDefault();
      event.stopPropagation();
    }
  },
  true,
);

document.addEventListener(
  "focusout",
  (event) => {
    if (anchor && event.target === anchor) hide();
  },
  true,
);

window.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || bubble.hidden) return;
  // Do not stop propagation: if focus left the hint, Escape should still reach
  // the subpage, menu or dialog that is open.
  hide();
});
window.addEventListener("resize", hide);
window.addEventListener("scroll", hide, true);
window.addEventListener("blur", hide);

const observer = new MutationObserver((records) => {
  for (const record of records) {
    if (record.type === "attributes") {
      if (record.target.matches?.(".hint")) syncHint(record.target);
      continue;
    }
    for (const node of record.addedNodes) {
      if (node.nodeType !== 1) continue;
      enhanceAll(node);
    }
  }
});
observer.observe(document.body, {
  childList: true,
  subtree: true,
  attributes: true,
  attributeFilter: ["title"],
});
enhanceAll();

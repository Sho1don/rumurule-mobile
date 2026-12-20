// Floating menu and the rename dialog.

import { restoreFocus, trapTab } from "./focus.js";

const menuRoot = document.querySelector("#menu");
const modal = document.querySelector("#modal");
const modalForm = document.querySelector("#modal-form");
const modalTitle = document.querySelector("#modal-title");
const modalInput = document.querySelector("#modal-input");
const modalCancel = document.querySelector("#modal-cancel");

let fine = false;
let menuOnClose = null;
let menuAnchor = null;
let menuAnimation = null;
let modalPreviousFocus = null;

function reducedMotion() {
  return (
    document.documentElement.dataset.motion === "reduced" ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function stopMenuAnimation() {
  if (!menuAnimation) return;
  const animation = menuAnimation;
  menuAnimation = null;
  animation.cancel();
}

// Explicit keyframes attached before the next paint keep the open and picker
// animations from painting the final state for a frame and replaying.
function animateMenu(isChoice) {
  stopMenuAnimation();
  if (reducedMotion()) return;
  const frames = isChoice
    ? [
        { opacity: 0, transform: "translateY(-6px) scale(0.94)" },
        { opacity: 1, transform: "translateY(0) scale(1)" },
      ]
    : [
        { opacity: 0, transform: "translateY(-4px)" },
        { opacity: 1, transform: "translateY(0)" },
      ];
  const animation = menuRoot.animate(frames, {
    duration: isChoice ? 240 : 120,
    easing: isChoice ? "cubic-bezier(0.2, 1.25, 0.35, 1)" : "ease",
    fill: "both",
  });
  menuAnimation = animation;
  const done = () => {
    if (menuAnimation === animation) menuAnimation = null;
    animation.cancel();
  };
  animation.addEventListener("finish", done, { once: true });
  animation.addEventListener("cancel", () => {
    if (menuAnimation === animation) menuAnimation = null;
  });
}

const CHECK = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor"
  stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M4.5 12.5 9.5 17.5 19.5 6.5"></path>
</svg>`;

function setActiveItem(buttons, index, focus = false) {
  for (let i = 0; i < buttons.length; i += 1) {
    buttons[i].tabIndex = i === index ? 0 : -1;
  }
  if (focus && buttons[index]) buttons[index].focus();
}

export function closeMenu({ restoreFocus: shouldRestore = false } = {}) {
  const anchor = menuAnchor;
  menuAnchor = null;
  const onClose = menuOnClose;
  menuOnClose = null;
  stopMenuAnimation();
  menuRoot.hidden = true;
  menuRoot.textContent = "";
  menuRoot.className = "menu";
  menuRoot.setAttribute("role", "menu");
  menuRoot.style.minWidth = "";
  menuRoot.style.transformOrigin = "";
  if (onClose) onClose();
  if (shouldRestore && anchor && anchor.isConnected) {
    const active = document.activeElement;
    if (!active || active === document.body || active === document.documentElement) {
      restoreFocus(anchor);
    }
  }
}

function placeMenu(anchor) {
  const rect = anchor.getBoundingClientRect();
  const width = menuRoot.offsetWidth;
  const height = menuRoot.offsetHeight;
  const left = Math.max(8, Math.min(rect.right - width, window.innerWidth - width - 8));
  let top = rect.bottom + 4;
  if (top + height > window.innerHeight - 8) {
    top = Math.max(8, rect.top - height - 4);
  }
  menuRoot.style.left = `${left}px`;
  menuRoot.style.top = `${top}px`;
}

// `checked` turns the menu into the picker behind the M3 popup fields.
export function openMenu(anchor, items, onPick, { onClose = null, choices = false } = {}) {
  if (!menuRoot.hidden) closeMenu();
  const isChoice = choices || items.some((item) => "checked" in item);
  menuRoot.textContent = "";
  menuRoot.className = isChoice ? "menu menu-choices" : "menu";
  menuRoot.setAttribute("role", isChoice ? "listbox" : "menu");
  menuOnClose = onClose;
  menuAnchor = anchor;

  const buttons = [];
  for (const item of items) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = item.danger ? "menu-item danger" : "menu-item";
    button.tabIndex = -1;
    if (isChoice) {
      button.setAttribute("role", "option");
      button.setAttribute("aria-selected", String(item.checked === true));
    } else {
      button.setAttribute("role", "menuitem");
    }
    button.append(Object.assign(document.createElement("span"), { textContent: item.label }));
    if (isChoice) {
      const mark = document.createElement("span");
      mark.className = "menu-check";
      if (item.checked) mark.innerHTML = CHECK;
      button.append(mark);
    }
    button.addEventListener("click", () => {
      closeMenu();
      if (anchor) restoreFocus(anchor);
      onPick(item.action);
    });
    menuRoot.append(button);
    buttons.push(button);
  }

  if (isChoice) {
    // The popup lines up with its field instead of shrinking to its longest option.
    menuRoot.style.minWidth = `${anchor.getBoundingClientRect().width}px`;
  }
  menuRoot.hidden = false;
  placeMenu(anchor);
  menuRoot.style.transformOrigin = isChoice ? "top center" : "";
  animateMenu(isChoice);

  let initial = 0;
  if (isChoice) {
    const checked = buttons.findIndex(
      (button) => button.getAttribute("aria-selected") === "true",
    );
    if (checked >= 0) initial = checked;
  }
  if (buttons.length) setActiveItem(buttons, initial, true);
}

menuRoot.addEventListener("focusin", (event) => {
  const button = event.target.closest?.(".menu-item");
  if (!button || !menuRoot.contains(button)) return;
  const buttons = [...menuRoot.querySelectorAll(".menu-item")];
  setActiveItem(buttons, buttons.indexOf(button));
});

function handleMenuKeydown(event) {
  if (menuRoot.hidden) return;
  const buttons = [...menuRoot.querySelectorAll(".menu-item")];
  if (!buttons.length) return;
  const inside =
    menuRoot.contains(event.target) || menuRoot.contains(document.activeElement);
  if (!inside) {
    // Focus can fall to body after a click on menu padding; recover it instead of letting Tab escape.
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeMenu({ restoreFocus: true });
      return;
    }
    if (event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      setActiveItem(buttons, event.shiftKey ? buttons.length - 1 : 0, true);
      return;
    }
    let target = null;
    if (event.key === "ArrowDown" || event.key === "Home") target = 0;
    else if (event.key === "ArrowUp" || event.key === "End") target = buttons.length - 1;
    if (target !== null) {
      event.preventDefault();
      event.stopPropagation();
      setActiveItem(buttons, target, true);
    }
    return;
  }
  let index = buttons.indexOf(document.activeElement);
  if (index < 0) {
    const target = event.target.closest?.(".menu-item");
    index = target ? buttons.indexOf(target) : 0;
  }
  if (index < 0) index = 0;

  let next = -1;
  if (event.key === "ArrowDown") next = (index + 1) % buttons.length;
  else if (event.key === "ArrowUp") next = (index - 1 + buttons.length) % buttons.length;
  else if (event.key === "Home") next = 0;
  else if (event.key === "End") next = buttons.length - 1;
  else if (event.key === "Tab") {
    next = event.shiftKey
      ? (index - 1 + buttons.length) % buttons.length
      : (index + 1) % buttons.length;
  }
  if (next >= 0) {
    event.preventDefault();
    event.stopPropagation();
    setActiveItem(buttons, next, true);
    return;
  }
  if (event.key === "Enter" || event.key === " " || event.key === "Spacebar") {
    event.preventDefault();
    event.stopPropagation();
    buttons[index].click();
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closeMenu({ restoreFocus: true });
  }
}

menuRoot.addEventListener("keydown", handleMenuKeydown);

// Trimmed text, or null on cancel.
export function askName({ title, label, value }) {
  modalPreviousFocus = document.activeElement;
  modalTitle.textContent = title;
  document.querySelector("#modal-label").textContent = label;
  modalInput.value = value;
  modal.hidden = false;
  modalInput.focus();
  modalInput.select();

  return new Promise((resolve) => {
    fine = (name) => {
      modal.hidden = true;
      fine = false;
      const target = modalPreviousFocus;
      modalPreviousFocus = null;
      restoreFocus(target);
      resolve(name);
    };
  });
}

function cancel() {
  if (fine) fine(null);
}

modalForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const name = modalInput.value.trim();
  if (!name) return;
  if (fine) fine(name);
});

modalCancel.addEventListener("click", cancel);

modal.addEventListener("click", (event) => {
  if (event.target === modal) cancel();
});

window.addEventListener(
  "pointerdown",
  (event) => {
    if (!menuRoot.hidden && !menuRoot.contains(event.target)) {
      // A popup field toggles its own list; another popup replaces the open list.
      const trigger = event.target.closest?.(".popup-trigger");
      if (trigger && trigger === menuAnchor) return;
      closeMenu();
    }
  },
  true,
);

window.addEventListener("keydown", (event) => {
  // Window-level fallbacks keep the modal and menu traps working even if focus fell to body.
  if (!modal.hidden) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
      return;
    }
    if (event.key === "Tab") {
      trapTab(event, modalForm);
      event.stopPropagation();
    }
    return;
  }
  if (!menuRoot.hidden && !menuRoot.contains(event.target)) {
    handleMenuKeydown(event);
    if (event.defaultPrevented) return;
  }
  if (event.key !== "Escape") return;
  if (!menuRoot.hidden) {
    event.preventDefault();
    closeMenu({ restoreFocus: true });
  }
});

window.addEventListener("resize", closeMenu);
window.addEventListener("blur", closeMenu);

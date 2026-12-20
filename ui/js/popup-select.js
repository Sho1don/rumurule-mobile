// M3 popup fields: the native <select> stays as the value holder so settings code keeps using `.value`, while the button and popup only mirror it.

import { closeMenu, openMenu } from "./menu.js";

const registry = [];

function selectedText(select) {
  return select.selectedOptions[0]?.textContent ?? "";
}

export function initPopupSelect(select) {
  const wrapper = select.closest(".popup-select");
  const trigger = wrapper?.querySelector(".popup-trigger");
  const label = wrapper?.querySelector(".popup-label");
  if (!trigger || !label) return;

  const entry = {
    select,
    sync() {
      label.textContent = selectedText(select) || "…";
      trigger.dataset.value = select.value;
      trigger.setAttribute("aria-expanded", "false");
    },
  };

  trigger.addEventListener("click", () => {
    if (trigger.getAttribute("aria-expanded") === "true") {
      closeMenu({ restoreFocus: true });
      return;
    }
    trigger.setAttribute("aria-expanded", "true");
    openMenu(
      trigger,
      [...select.options].map((option) => ({
        label: option.textContent,
        action: option.value,
        checked: option.value === select.value,
      })),
      (value) => {
        trigger.setAttribute("aria-expanded", "false");
        if (select.value === value) return;
        select.value = value;
        // The existing handlers still listen on the native control.
        select.dispatchEvent(new Event("change", { bubbles: true }));
        entry.sync();
      },
      {
        choices: true,
        onClose: () => trigger.setAttribute("aria-expanded", "false"),
      },
    );
  });

  // Arrow keys walk the list the way a native select would.
  trigger.addEventListener("keydown", (event) => {
    const options = [...select.options];
    if (!options.length) return;
    let index = options.findIndex((option) => option.value === select.value);
    if (index < 0) index = 0;
    let next = -1;
    if (event.key === "ArrowDown") next = (index + 1) % options.length;
    else if (event.key === "ArrowUp") next = (index - 1 + options.length) % options.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = options.length - 1;
    if (next < 0) return;
    event.preventDefault();
    select.value = options[next].value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
    entry.sync();
  });

  registry.push(entry);
  entry.sync();
}

export function syncPopupSelects() {
  for (const entry of registry) entry.sync();
}

document.addEventListener("rumurule:locale", syncPopupSelects);

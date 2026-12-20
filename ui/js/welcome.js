// First run: install the helper and the polkit rule once, so later connects ask for no password.

import { invoke } from "./api.js";
import { restoreFocus, trapTab } from "./focus.js";
import { t } from "./i18n.js";
import { appendLog } from "./log.js";

const root = document.querySelector("#welcome");
const card = root?.querySelector(".welcome-card") ?? null;
const setup = document.querySelector("#welcome-setup");
const later = document.querySelector("#welcome-later");
const status = document.querySelector("#welcome-status");

const KEY = "rumurule.setup";

// Keep the i18n key, not the text: the language switch repaints this line.
let statusKey = null;
let statusVars = null;
let busy = false;
let installed = false;
let previousFocus = null;

function setStatus(key, tone = "", vars = null) {
  statusKey = key;
  statusVars = vars;
  status.textContent = t(key, vars);
  status.dataset.tone = tone;
}

function setStatusRaw(text, tone = "") {
  statusKey = null;
  status.textContent = text;
  status.dataset.tone = tone;
}

function setBusy(value) {
  busy = value;
  setup.disabled = value;
  later.disabled = value;
  setup.textContent = t(value ? "welcome.waiting" : "welcome.setup");
}

function show() {
  if (root.hidden) {
    previousFocus = document.activeElement;
    root.hidden = false;
  }
  // Start at the top on compact screens; focusing the bottom button would scroll the tall card past its title.
  root.scrollTop = 0;
  (card || setup).focus({ preventScroll: true });
}

function close() {
  const wasOpen = !root.hidden;
  root.hidden = true;
  const target = previousFocus;
  previousFocus = null;
  restoreFocus(target);
  if (wasOpen) document.dispatchEvent(new CustomEvent("rumurule:welcome-closed"));
}

function dismiss() {
  if (busy) return;
  localStorage.setItem(KEY, "later");
  close();
}

async function runSetup() {
  setBusy(true);
  setStatus("welcome.password");
  try {
    await invoke("helper_install");
    localStorage.setItem(KEY, "done");
    installed = true;
    setStatus("welcome.installed");
    setup.textContent = t("welcome.ready");
    appendLog("setup: privileged helper installed");
    setTimeout(() => {
      setBusy(false);
      setStatus("welcome.setup");
      close();
    }, 1100);
  } catch (error) {
    setStatusRaw(String(error), "error");
    appendLog(`setup error: ${error}`);
    setBusy(false);
  }
}

if (root) {
  setup.addEventListener("click", runSetup);
  later.addEventListener("click", dismiss);
  root.addEventListener("click", (event) => {
    if (event.target === root) dismiss();
  });
}

// Window-level so the trap still catches Tab if a click inside the card leaves focus on body.
window.addEventListener("keydown", (event) => {
  if (!root || root.hidden) return;
  if (event.key === "Escape") {
    event.preventDefault();
    dismiss();
    return;
  }
  if (event.key === "Tab") {
    trapTab(event, card || root);
  }
});

export async function initWelcome() {
  if (!root) return;

  const skip = localStorage.getItem(KEY);
  if (skip === "done" || skip === "later") return;

  let state = null;
  try {
    state = await invoke("setup_state");
  } catch (error) {
    appendLog(`setup state error: ${error}`);
  }
  // Installed and owned by this user, so the dialog has nothing to ask.
  if (state?.installed && state.userMatches) {
    localStorage.setItem(KEY, "done");
    return;
  }

  if (state) {
    if (!state.polkit) {
      setStatus("welcome.pkexecMissing", "error");
    } else if (!state.xray) {
      setStatus("welcome.xrayMissing", "error");
    }
  }
  show();
}

// Settings reopens it even after "later".
export async function openWelcome() {
  if (!root) return;
  setBusy(false);
  setStatus("welcome.setup");
  show();
  try {
    const state = await invoke("setup_state");
    if (state?.installed && state.userMatches) {
      setStatus("welcome.alreadySetUp");
    }
  } catch {
    // Informational only: the install button still works.
  }
}

// data-i18n text repaints itself; the button and the status are built here, so they miss that pass.
document.addEventListener("rumurule:locale", () => {
  if (busy) {
    setup.textContent = t("welcome.waiting");
  } else if (installed) {
    setup.textContent = t("welcome.ready");
  } else {
    setup.textContent = t("welcome.setup");
  }
  if (statusKey) status.textContent = t(statusKey, statusVars);
});

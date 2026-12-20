// A full-height page that slides over the app, with its own header and a back button; Settings rows open one of these instead of leaving the app.

import { restoreFocus, trapTab } from "./focus.js";

const root = document.querySelector("#subpage");
const scrim = document.querySelector("#subpage-scrim");
const title = document.querySelector("#subpage-title");
const body = document.querySelector("#subpage-body");
const back = document.querySelector("#subpage-back");

const CLOSE_MS = 380;
const motionQuery = window.matchMedia?.("(prefers-reduced-motion: reduce)") ?? null;

function reducedMotion() {
  return (
    document.documentElement.dataset.motion === "reduced" ||
    motionQuery?.matches === true
  );
}
let closeTimer = 0;
let dismissed = null;
let historyOpen = false;
let expectBack = false;
let previousFocus = null;

export function isSubpageOpen() {
  return root ? !root.hidden && root.classList.contains("open") : false;
}

/** Show `content` under `heading`; a second call swaps the page in place. */
export function openSubpage({ heading, content, onClose = null }) {
  if (!root) return;
  const wasOpen = isSubpageOpen();
  const wasClosing = !root.hidden && !wasOpen;
  window.clearTimeout(closeTimer);
  closeTimer = 0;
  if (wasClosing) {
    // Reopening during the slide-out cancels the pending close: finish the old
    // callback and reuse its history entry so a late popstate cannot close the new page.
    const oldCallback = dismissed;
    dismissed = null;
    if (oldCallback) oldCallback();
  }
  dismissed = onClose;
  if (!wasOpen && !wasClosing) previousFocus = document.activeElement;
  title.textContent = heading;
  body.textContent = "";
  body.append(content);

  // Android back closes the page instead of leaving the app.
  if (!wasOpen && !historyOpen) {
    history.pushState({ subpage: true }, "");
    historyOpen = true;
  }

  scrim.hidden = false;
  root.hidden = false;
  root.setAttribute("aria-hidden", "false");
  // Force a frame at the off-screen position so the slide has a start point.
  void root.offsetWidth;
  void scrim.offsetWidth;
  root.classList.add("open");
  scrim.classList.add("open");
  back.focus();
}

export function closeSubpage() {
  if (!root || root.hidden || !root.classList.contains("open")) return;
  root.classList.remove("open");
  scrim.classList.remove("open");
  root.setAttribute("aria-hidden", "true");
  const target = previousFocus;
  previousFocus = null;
  restoreFocus(target);
  const finish = () => {
    closeTimer = 0;
    root.hidden = true;
    scrim.hidden = true;
    body.textContent = "";
    // Pop history only once the slide finished, so reopening during the close
    // can keep the entry instead of racing an asynchronous history.back().
    if (historyOpen) {
      historyOpen = false;
      expectBack = true;
      history.back();
    }
    const callback = dismissed;
    dismissed = null;
    if (callback) callback();
  };
  if (reducedMotion()) {
    finish();
    return;
  }
  closeTimer = window.setTimeout(finish, CLOSE_MS);
}

if (root) {
  back.addEventListener("click", closeSubpage);
  window.addEventListener("keydown", (event) => {
    if (!isSubpageOpen()) return;
    if (event.key === "Escape") {
      closeSubpage();
      return;
    }
    if (event.key === "Tab") trapTab(event, root);
  });
  window.addEventListener("popstate", () => {
    if (expectBack) {
      expectBack = false;
      return;
    }
    historyOpen = false;
    if (isSubpageOpen()) closeSubpage();
  });
}

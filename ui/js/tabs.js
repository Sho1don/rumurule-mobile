// Floating section dock: one visible view at a time, switchable by swipe.

import { createDockPill } from "./dock-pill.js";

const STORAGE_KEY = "rumurule.tab";
const SCROLL_KEY = "rumurule.scroll";
const DEFAULT_TAB = "home";

// Drag shorter than this just bounces back; a quick flick counts as a swipe.
const SWIPE_MIN = 48;
const FLICK_DISTANCE = 24;
const FLICK_TIME = 280;

const DURATION = 250;
const EASE = "cubic-bezier(0.2, 0, 0, 1)";

const tabs = [...document.querySelectorAll("[data-tab]")];
const names = tabs.map((tab) => tab.dataset.tab);
const app = document.querySelector(".app");
const dock = document.querySelector(".dock");

let drag = null;
const viewAnimations = new Map();

function reducedMotion() {
  return (
    document.documentElement.dataset.motion === "reduced" ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function viewOf(name) {
  return document.querySelector(`#view-${name}`);
}

function activeTab() {
  return tabs.find((tab) => tab.getAttribute("aria-selected") === "true")?.dataset.tab;
}

function adjacent(name, step) {
  const index = names.indexOf(name) + step;
  return index >= 0 && index < names.length ? names[index] : null;
}

// Travel direction to `name`: -1 back, 1 forward, 0 stay.
function stepTo(name) {
  const from = names.indexOf(activeTab());
  const to = names.indexOf(name);
  if (from < 0 || to < 0 || from === to) return 0;
  return to > from ? 1 : -1;
}

const pill = createDockPill({
  dock,
  tabs,
  activeTab,
  onSelect: (name) => activate(name, { slide: stepTo(name) }),
});

function cancelViewAnimation(view) {
  const animation = viewAnimations.get(view);
  if (!animation) return;
  viewAnimations.delete(view);
  animation.cancel();
}

function clearAnimations() {
  for (const tab of tabs) {
    const view = viewOf(tab.dataset.tab);
    cancelViewAnimation(view);
    view.classList.remove("slide-from-right", "slide-from-left", "fade-through");
  }
}

// Web Animations replaces the old class + forced-reflow dance: the animation is
// attached in the same task the view becomes visible, with an explicit end
// keyframe, so WebKit never paints a frame of the final state and restarts it.
function animateView(view, from, to, duration) {
  cancelViewAnimation(view);
  if (reducedMotion()) return;
  const animation = view.animate([from, to], {
    duration,
    easing: EASE,
    fill: "both",
  });
  viewAnimations.set(view, animation);
  const done = () => {
    if (viewAnimations.get(view) === animation) viewAnimations.delete(view);
    animation.cancel();
  };
  animation.addEventListener("finish", done, { once: true });
  animation.addEventListener("cancel", () => {
    if (viewAnimations.get(view) === animation) viewAnimations.delete(view);
  });
}

// Shared axis X: the incoming view travels from the swipe direction while fading in, which keeps the section order.
function playSlide(name, step) {
  const offset = step > 0 ? 30 : -30;
  animateView(
    viewOf(name),
    { opacity: 0, transform: `translateX(${offset}px)` },
    { opacity: 1, transform: "translateX(0)" },
    DURATION,
  );
}

// Fade through: a check has no direction, so the view surfaces from 92% scale like the M3 pattern.
function playFade(name) {
  animateView(
    viewOf(name),
    { opacity: 0, transform: "scale(0.92)" },
    { opacity: 1, transform: "scale(1)" },
    DURATION,
  );
}

// Scroll offsets per section: closing to the tray kills the web process, so the DOM comes back empty.
const scrollMemory = readScrolls();
let scrollTimer = 0;

function readScrolls() {
  try {
    return JSON.parse(localStorage.getItem(SCROLL_KEY) || "{}");
  } catch {
    return {};
  }
}

function saveScroll(name, top) {
  scrollMemory[name] = top;
  // Writes go out in batches; the Rust side waits out the last flush before the web process is stopped.
  clearTimeout(scrollTimer);
  scrollTimer = setTimeout(() => {
    try {
      localStorage.setItem(SCROLL_KEY, JSON.stringify(scrollMemory));
    } catch {
      // Storage can be disabled; positions then last for this view only.
    }
  }, 150);
}

function restoreScroll(name, tries = 0) {
  const view = viewOf(name);
  const top = scrollMemory[name];
  if (!view || !top) return;
  if (view.dataset.active !== "true" || tries > 40) return;
  view.scrollTop = top;
  // A list that has not rendered yet clamps the offset to zero.
  if (Math.abs(view.scrollTop - top) > 1) {
    requestAnimationFrame(() => restoreScroll(name, tries + 1));
  }
}

function activate(name, { persist = true, slide = 0, fade = false } = {}) {
  if (!names.includes(name)) return;
  const previous = activeTab();

  for (const tab of tabs) {
    const selected = tab.dataset.tab === name;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    viewOf(tab.dataset.tab).dataset.active = String(selected);
  }

  pill.sync();

  if (persist) {
    try {
      localStorage.setItem(STORAGE_KEY, name);
    } catch {
      // Storage disabled.
    }
  }

  restoreScroll(name);

  // Swipe and dock tap carry a direction, a check fades, the first restore animates nothing.
  if (slide || fade) {
    clearAnimations();
    if (slide) playSlide(name, slide);
    else playFade(name);
  } else if (previous !== name) {
    clearAnimations();
  }

  document.dispatchEvent(new CustomEvent("viewchange", { detail: name }));
}

function releaseView(view) {
  if (!view) return;
  view.style.transition = "";
  void view.offsetWidth;
  view.style.transform = "";
}

function startDrag(event) {
  if (event.pointerType === "mouse" && event.button !== 0) return;
  if (event.target.closest("input, textarea, select, button, a, label, pre, code")) {
    return;
  }

  drag = {
    id: event.pointerId,
    x: event.clientX,
    y: event.clientY,
    time: performance.now(),
    name: activeTab(),
    view: viewOf(activeTab()),
    axis: null,
  };
}

function moveDrag(event) {
  if (!drag || event.pointerId !== drag.id || !drag.view) return;

  const dx = event.clientX - drag.x;
  const dy = event.clientY - drag.y;

  if (!drag.axis) {
    if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return;
    // Vertical movement belongs to the scrolling list, not to the swipe.
    drag.axis = Math.abs(dx) > Math.abs(dy) * 1.2 ? "x" : "y";
    if (drag.axis === "y") {
      drag = null;
      return;
    }
    drag.view.style.transition = "none";
  }

  const step = dx < 0 ? 1 : -1;
  // Resist dragging past the first or last section.
  const factor = adjacent(drag.name, step) ? 0.38 : 0.1;
  drag.view.style.transform = `translateX(${dx * factor}px)`;
}

function endDrag(event, cancelled = false) {
  if (!drag) return;
  const { id, name, view, x, time, axis } = drag;
  drag = null;
  if (event.pointerId !== id) return;

  if (cancelled || axis !== "x") {
    releaseView(view);
    return;
  }

  const dx = event.clientX - x;
  const elapsed = performance.now() - time;
  const flick = Math.abs(dx) > FLICK_DISTANCE && elapsed < FLICK_TIME;
  const passed = Math.abs(dx) > Math.min(90, Math.max(SWIPE_MIN, window.innerWidth * 0.1)) || flick;
  const step = dx < 0 ? 1 : -1;
  const target = passed ? adjacent(name, step) : null;
  if (target) {
    activate(target, { slide: step });
    // The outgoing view is already hidden; clear its drag transform without starting a transition.
    releaseView(view);
  } else {
    releaseView(view);
  }
}

// For callers outside the dock, e.g. after starting a check.
export function showTab(name, options = {}) {
  // Without an explicit direction the view travels like a swipe would.
  const slide = options.fade ? 0 : stepTo(name);
  activate(name, { slide, ...options });
}

export function initTabs() {
  let saved = null;
  try {
    saved = localStorage.getItem(STORAGE_KEY);
  } catch {
    // Storage unavailable: start on the default tab.
  }

  activate(saved && names.includes(saved) ? saved : DEFAULT_TAB, { persist: false });

  for (const tab of tabs) {
    tab.addEventListener("click", () =>
      activate(tab.dataset.tab, { slide: stepTo(tab.dataset.tab) }),
    );
    const view = viewOf(tab.dataset.tab);
    view.addEventListener(
      "scroll",
      () => {
        if (view.dataset.active === "true") saveScroll(tab.dataset.tab, view.scrollTop);
      },
      { passive: true },
    );
  }

  app.addEventListener("pointerdown", startDrag);
  window.addEventListener("pointermove", moveDrag, { passive: true });
  window.addEventListener("pointerup", endDrag);
  window.addEventListener("pointercancel", (event) => endDrag(event, true));

  dock.addEventListener("pointerdown", pill.begin);
  window.addEventListener("pointermove", pill.move, { passive: true });
  window.addEventListener("pointerup", pill.end);
  window.addEventListener("pointercancel", (event) => pill.end(event, true));

  // Snap on resize: the capsule must not fly across the dock when the geometry changes.
  window.addEventListener("resize", () => pill.snap());
  if (typeof ResizeObserver === "function") {
    new ResizeObserver(() => pill.snap()).observe(dock);
  }

  document.addEventListener("keydown", (event) => {
    if (!event.target.matches("[data-tab]")) return;
    const index = names.indexOf(event.target.dataset.tab);
    const last = tabs.length - 1;
    let nextIndex = null;
    let step = 0;
    if (event.key === "ArrowRight") {
      nextIndex = (index + 1) % tabs.length;
      step = 1;
    } else if (event.key === "ArrowLeft") {
      nextIndex = (index - 1 + tabs.length) % tabs.length;
      step = -1;
    } else if (event.key === "Home") {
      nextIndex = 0;
      step = index === 0 ? 0 : -1;
    } else if (event.key === "End") {
      nextIndex = last;
      step = index === last ? 0 : 1;
    }
    if (nextIndex === null) return;
    event.preventDefault();
    const next = tabs[nextIndex];
    activate(next.dataset.tab, { slide: step });
    next.focus();
  });
}

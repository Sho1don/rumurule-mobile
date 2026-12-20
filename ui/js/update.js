// Update check: one GitHub lookup per launch, one dialog per version.

import { invoke, listen } from "./api.js";
import { restoreFocus, trapTab } from "./focus.js";
import { t } from "./i18n.js";
import { appendLog } from "./log.js";

const SEEN_KEY = "rumurule.updateSeen";

function close(root, previous, onKey) {
  if (!root.isConnected) return;
  window.removeEventListener("keydown", onKey);
  root.remove();
  restoreFocus(previous);
}

function showDialog(info) {
  // First-run welcome sits above this dialog; wait until it closes instead of stealing focus behind it.
  const welcome = document.querySelector("#welcome");
  if (welcome && !welcome.hidden) {
    document.addEventListener("rumurule:welcome-closed", () => showDialog(info), { once: true });
    return;
  }
  const inApp = Boolean(info.apkUrl && info.sha256Url);
  const previous = document.activeElement;
  const root = document.createElement("div");
  root.className = "modal";

  const box = document.createElement("div");
  box.className = "dialog";
  box.setAttribute("role", "dialog");
  box.setAttribute("aria-modal", "true");
  box.setAttribute("aria-labelledby", "update-title");
  box.setAttribute("aria-describedby", "update-text");

  const title = document.createElement("h2");
  title.id = "update-title";
  title.textContent = t("update.title");

  const text = document.createElement("p");
  text.id = "update-text";
  text.textContent = t("update.text", { version: info.version });

  const status = document.createElement("p");
  status.id = "update-status";
  status.className = "muted update-status";
  status.setAttribute("role", "status");
  status.setAttribute("aria-live", "polite");
  status.hidden = true;

  const progress = document.createElement("div");
  progress.className = "update-progress";
  progress.hidden = true;
  progress.setAttribute("aria-hidden", "true");
  const fill = document.createElement("span");
  progress.append(fill);

  const actions = document.createElement("div");
  actions.className = "dialog-actions";

  const later = document.createElement("button");
  later.className = "text";
  later.type = "button";
  later.textContent = t("update.later");

  const download = document.createElement("button");
  download.className = "tonal";
  download.type = "button";
  download.textContent = t(inApp ? "update.downloadInstall" : "update.download");

  let busy = false;
  let downloadedPath = null;
  let unlisten = null;

  const remember = () => localStorage.setItem(SEEN_KEY, info.version);
  const setStatus = (message, error = false) => {
    status.hidden = !message;
    status.textContent = message || "";
    status.dataset.tone = error ? "error" : "";
  };
  const stopListening = () => {
    if (!unlisten) return;
    const off = unlisten;
    unlisten = null;
    off.then((fn) => fn?.()).catch(() => {});
  };
  const finishBusy = (label) => {
    busy = false;
    later.disabled = false;
    download.disabled = false;
    download.textContent = label;
  };
  const onKey = (event) => {
    if (!root.isConnected) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (!busy) dismiss();
      return;
    }
    if (event.key === "Tab") {
      trapTab(event, box);
      event.stopPropagation();
    }
  };
  const dismiss = () => {
    if (busy) return;
    stopListening();
    remember();
    close(root, previous, onKey);
  };

  async function openInstaller(path) {
    try {
      const outcome = await invoke("update_install", { path });
      if (outcome?.needsPermission) {
        progress.hidden = true;
        fill.style.width = "0%";
        finishBusy(t("update.install"));
        setStatus(t("update.allowInstall"));
        return;
      }
      remember();
      appendLog("update: installer opened");
      stopListening();
      close(root, previous, onKey);
    } catch (error) {
      progress.hidden = true;
      fill.style.width = "0%";
      finishBusy(downloadedPath ? t("update.install") : t(inApp ? "update.downloadInstall" : "update.download"));
      setStatus(t("update.failed", { reason: String(error) }), true);
      appendLog(`update install: ${error}`);
    }
  }

  function showProgress(percent) {
    if (percent !== null) fill.style.width = `${percent}%`;
    const label =
      percent === null ? t("update.downloadingWait") : t("update.downloading", { percent });
    download.textContent = label;
    setStatus(label);
  }

  async function startDownload() {
    if (busy) return;
    busy = true;
    later.disabled = true;
    download.disabled = true;
    progress.hidden = false;
    fill.style.width = "0%";
    showProgress(0);
    unlisten = listen("update-progress", (event) => {
      const payload = event.payload;
      if (!payload || payload.version !== info.version) return;
      const percent =
        typeof payload.percent === "number"
          ? Math.max(0, Math.min(100, Math.round(payload.percent)))
          : null;
      showProgress(percent);
    });
    try {
      const result = await invoke("update_download", {
        url: info.apkUrl,
        checksum: info.sha256Url,
        version: info.version,
      });
      downloadedPath = result.path;
      stopListening();
      fill.style.width = "100%";
      download.textContent = t("update.installing");
      setStatus(t("update.installing"));
      await openInstaller(downloadedPath);
    } catch (error) {
      stopListening();
      progress.hidden = true;
      fill.style.width = "0%";
      finishBusy(t("update.downloadInstall"));
      setStatus(t("update.failed", { reason: String(error) }), true);
      appendLog(`update download: ${error}`);
    }
  }

  later.addEventListener("click", dismiss);
  download.addEventListener("click", () => {
    if (downloadedPath) {
      if (busy) return;
      busy = true;
      later.disabled = true;
      download.disabled = true;
      openInstaller(downloadedPath);
      return;
    }
    if (inApp) {
      startDownload();
      return;
    }
    remember();
    invoke("open_url", { url: info.apkUrl || info.url }).catch((error) =>
      appendLog(`update: ${error}`),
    );
    stopListening();
    close(root, previous, onKey);
  });

  root.addEventListener("click", (event) => {
    if (event.target === root) dismiss();
  });
  window.addEventListener("keydown", onKey);

  actions.append(later, download);
  box.append(title, text, status, progress, actions);
  root.append(box);
  document.body.append(root);
  later.focus();
}

export async function checkForUpdate() {
  let info = null;
  try {
    info = await invoke("update_check");
  } catch (error) {
    appendLog(`update check: ${error}`);
    return;
  }
  if (!info?.version) return;
  // One dialog per version: "Later" still means later, not every launch.
  if (localStorage.getItem(SEEN_KEY) === info.version) return;
  showDialog(info);
}

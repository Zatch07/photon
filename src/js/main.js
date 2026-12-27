import { api, listenEvent } from "./api.js";
import { applyRemoteInput, unmountInputCheck } from "./components/input-check.js";
import { openSessionModal } from "./components/session-modal.js";
import { openSetupModal } from "./components/setup-modal.js";
import { appendChatMessage, renderDashboard, updateTelemetryUI } from "./pages/dashboard.js";
import { renderFriends } from "./pages/friends.js";
import { appendLogEntry, renderLogs } from "./pages/logs.js";
import { renderSettings } from "./pages/settings.js";
import { copyFriendCode, EMPTY_TELEMETRY, saveLastPeer, shortId, showToast, store } from "./state.js";

const pageRoot = document.getElementById("page-root");
const ROUTE_INDEX = { dashboard: 0, friends: 1, logs: 2, settings: 3 };

function getMissingDepsList(dep) {
  if (!dep) return [];
  const missing = [];
  if (!dep.sunshineInstalled) missing.push("Sunshine");
  if (!dep.moonlightInstalled) missing.push("Moonlight");
  const isWindows = /Win/i.test(navigator.platform || navigator.userAgent || "");
  if (isWindows && dep.gamepadSupported && !dep.gamepadInstalled) missing.push("ViGEmBus");
  return missing;
}

function updateTopbar() {
  const usernameEl = document.getElementById("topbar-username");
  const sidebarIdEl = document.getElementById("sidebar-endpoint-id");
  const networkBadge = document.getElementById("network-badge");
  const networkBadgeText = document.getElementById("network-badge-text");
  const modeToggle = document.getElementById("mode-toggle");
  const clientBtn = document.getElementById("mode-client-btn");
  const hostBtn = document.getElementById("mode-host-btn");

  if (usernameEl) usernameEl.textContent = store.identity.username || "local-pc";
  if (sidebarIdEl) {
    sidebarIdEl.textContent = shortId(store.identity.endpointId);
    sidebarIdEl.title = store.identity.endpointId || "";
  }
  if (networkBadge && networkBadgeText) {
    networkBadgeText.textContent = store.networkReady ? "P2P Online" : "Connecting…";
    networkBadge.className = store.networkReady ? "badge badge-online" : "badge";
  }

  const depsPill = document.getElementById("deps-warning-pill");
  if (depsPill) {
    const missing = getMissingDepsList(store.depStatus);
    depsPill.classList.toggle("hidden", missing.length === 0);
    if (missing.length > 0) {
      depsPill.title = `Must install dependencies in Settings → Streaming Engines (missing: ${missing.join(", ")})`;
      depsPill.textContent = `Missing: ${missing.join(", ")}`;
    }
  }

  modeToggle?.setAttribute("data-active", store.mode);
  modeToggle?.classList.toggle("is-locked", Boolean(store.activeSession));
  if (modeToggle) {
    modeToggle.title = store.activeSession
      ? "Disconnect the active session before switching mode"
      : "";
  }
  clientBtn?.classList.toggle("active", store.mode === "client");
  hostBtn?.classList.toggle("active", store.mode === "host");
  document.body.dataset.mode = store.mode;
}

function updateNavIndicator() {
  const indicator = document.getElementById("nav-indicator");
  if (!indicator) return;
  const idx = ROUTE_INDEX[store.route] ?? 0;
  // Each nav button is 36px tall with a 2px gap.
  indicator.style.transform = `translateY(${idx * 38}px)`;
}

function updateBadges() {
  const badge = document.getElementById("requests-badge");
  if (!badge) return;
  const count = store.friendRequests.length;
  badge.textContent = String(count);
  badge.classList.toggle("hidden", count === 0);
}

function navigate(route) {
  store.route = route;
  document.querySelectorAll(".nav-item").forEach((btn) => {
    btn.classList.toggle("active", btn.getAttribute("data-route") === route);
  });
  updateNavIndicator();
  renderCurrentPage(true);
}

async function renderCurrentPage(animate = false) {
  if (!pageRoot) return;
  unmountInputCheck();
  const ctx = { navigate, rerender: () => renderCurrentPage(false), updateTopbar, updateBadges };

  if (animate) {
    pageRoot.classList.remove("page-enter");
    void pageRoot.offsetWidth;
    pageRoot.classList.add("page-enter");
  }

  if (store.route === "friends") {
    renderFriends(pageRoot, ctx);
  } else if (store.route === "logs") {
    renderLogs(pageRoot, ctx);
  } else if (store.route === "settings") {
    try {
      store.audioApps = await api.listAudioApps();
    } catch {
      store.audioApps = [];
    }
    renderSettings(pageRoot, ctx);
  } else {
    renderDashboard(pageRoot, ctx);
  }
}

function bindWindowControls() {
  const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();
  if (!appWindow) return;

  document.getElementById("win-min-btn")?.addEventListener("click", () => {
    appWindow.minimize().catch(() => {});
  });
  document.getElementById("win-max-btn")?.addEventListener("click", () => {
    appWindow.toggleMaximize().catch(() => {});
  });
  document.getElementById("win-close-btn")?.addEventListener("click", () => {
    appWindow.close().catch(() => {});
  });
}

function bindGlobalControls() {
  bindWindowControls();

  document.getElementById("deps-warning-pill")?.addEventListener("click", () => {
    navigate("settings");
    setTimeout(() => {
      document.getElementById("streaming-engines-section")?.scrollIntoView({ behavior: "smooth", block: "center" });
    }, 60);
  });

  document.querySelectorAll(".nav-item").forEach((btn) => {
    btn.addEventListener("click", () => {
      navigate(btn.getAttribute("data-route"));
    });
  });

  document.querySelectorAll(".mode-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const nextMode = btn.getAttribute("data-mode");
      if (nextMode === store.mode) return;
      if (store.activeSession) {
        showToast(
          "Disconnect the current session before switching between Host and Client mode.",
          "error"
        );
        return;
      }
      try {
        store.mode = await api.setMode(nextMode);
        updateTopbar();
        renderCurrentPage(false);
        showToast(
          `Switched to ${store.mode === "host" ? "Host (Sunshine)" : "Client (Moonlight)"} mode.`
        );
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });

  const copyBtn = document.getElementById("copy-code-btn");
  const copyLabel = copyBtn?.querySelector(".copy-label");
  copyBtn?.addEventListener("click", async () => {
    const ok = await copyFriendCode();
    if (!ok) return;
    copyBtn.classList.add("copied");
    if (copyLabel) copyLabel.textContent = "Copied";
    window.setTimeout(() => {
      copyBtn.classList.remove("copied");
      if (copyLabel) copyLabel.textContent = "Copy Friend Code";
    }, 1500);
  });
}

async function subscribeBackendEvents() {
  await listenEvent("photon://network-status", (payload) => {
    store.networkReady = Boolean(payload?.ready);
    if (payload?.error) {
      showToast(`P2P network error: ${payload.error}`, "error");
    }
    updateTopbar();
    if (store.route === "dashboard") {
      renderCurrentPage(false);
    }
  });

  await listenEvent("photon://presence", (payload) => {
    const friend = store.friends.find((f) => f.endpointId === payload.endpointId);
    if (friend) {
      friend.status = payload.status;
      if (payload.username) friend.username = payload.username;
      if (payload.lastSeenAt) friend.lastSeenAt = payload.lastSeenAt;
      if (typeof payload.latencyMs === "number") {
        friend.latencyMs = payload.latencyMs;
      } else if (payload.status === "offline") {
        friend.latencyMs = null;
      }
      if (payload.peerOs) {
        friend.peerOs = payload.peerOs;
      } else if (payload.status === "offline") {
        friend.peerOs = null;
      }
      if (store.route === "dashboard") {
        renderCurrentPage(false);
      }
    }
  });

  await listenEvent("photon://friend-request", (req) => {
    const idx = store.friendRequests.findIndex((r) => r.endpointId === req.endpointId);
    if (idx >= 0) {
      store.friendRequests[idx] = req;
    } else {
      store.friendRequests.unshift(req);
    }
    updateBadges();
    showToast(`Friend request from ${req.username}.`, "success");
    if (store.route === "friends") {
      renderCurrentPage(false);
    }
  });

  await listenEvent("photon://friend-accepted", (friend) => {
    store.friendRequests = store.friendRequests.filter((r) => r.endpointId !== friend.endpointId);
    const idx = store.friends.findIndex((f) => f.endpointId === friend.endpointId);
    if (idx >= 0) {
      store.friends[idx] = friend;
    } else {
      store.friends.push(friend);
    }
    updateBadges();
    showToast(`${friend.username} accepted your friend request.`, "success");
    if (store.route === "dashboard" || store.route === "friends") {
      renderCurrentPage(false);
    }
  });

  await listenEvent("photon://session-request", (prompt) => {
    store.pendingSession = prompt;
    openSessionModal(prompt, () => {
      if (store.pendingSession?.sessionId === prompt.sessionId) {
        renderCurrentPage(false);
      }
    });
    if (store.route === "dashboard") {
      renderCurrentPage(false);
    }
  });

  await listenEvent("photon://session-request-cleared", (sessionId) => {
    if (store.pendingSession?.sessionId === sessionId) {
      store.pendingSession = null;
      if (store.route === "dashboard") {
        renderCurrentPage(false);
      }
    }
  });

  await listenEvent("photon://focus-pending-session", () => {
    if (store.pendingSession) {
      navigate("dashboard");
      openSessionModal(store.pendingSession, () => {
        renderCurrentPage(false);
      });
    }
  });

  const syncSessions = (list) => {
    const arr = Array.isArray(list) ? list : [];
    const prevIds = new Set(store.activeSessions.map((s) => s.peerEndpointId));
    const nextIds = new Set(arr.map((s) => s.peerEndpointId));
    for (const oldId of prevIds) {
      if (!nextIds.has(oldId)) {
        delete store.remoteInputs[oldId];
        delete store.telemetryByPeer[oldId];
      }
    }
    store.activeSessions = arr;
    store.activeSession = arr[0] || null;
    if (store.activeSession?.role === "client" && store.activeSession.peerEndpointId) {
      saveLastPeer(store.activeSession.peerEndpointId, store.activeSession.peerUsername);
    }
    if (arr.length === 0) {
      store.remoteInput = { mouse: false, keyboard: false, gamepad: false, gamepadConnected: false };
      store.remoteInputs = {};
      store.telemetry = { ...EMPTY_TELEMETRY };
      store.telemetryByPeer = {};
      store.chatMessages = [];
    }
    updateTopbar();
    if (store.route === "dashboard") {
      renderCurrentPage(false);
    }
  };

  await listenEvent("photon://sessions-state", syncSessions);

  await listenEvent("photon://session-state", (session) => {
    if (store.activeSessions.length <= 1) {
      syncSessions(session ? [session] : []);
    }
  });

  await listenEvent("photon://telemetry", (payload) => {
    const clean = {
      peerEndpointId: payload?.peerEndpointId || null,
      connected: Boolean(payload?.connected),
      pathKind: payload?.pathKind || "unknown",
      rttMs: typeof payload?.rttMs === "number" ? payload.rttMs : null,
      txMbps: typeof payload?.txMbps === "number" ? payload.txMbps : 0,
      rxMbps: typeof payload?.rxMbps === "number" ? payload.rxMbps : 0,
      relayUrl: payload?.relayUrl || null,
    };
    if (clean.peerEndpointId) {
      store.telemetryByPeer[clean.peerEndpointId] = clean;
    }
    store.telemetry = clean;
    if (store.route === "dashboard") {
      updateTelemetryUI(clean);
    }
  });

  await listenEvent("photon://chat-message", (msg) => {
    if (!msg?.text) return;
    store.chatMessages.push(msg);
    if (store.chatMessages.length > 50) store.chatMessages.shift();
    if (store.route === "dashboard" && store.activeSessions.length > 0) {
      appendChatMessage(msg);
    } else if (!msg.fromSelf) {
      showToast(`${msg.sender}: ${msg.text.slice(0, 60)}`);
    }
  });

  await listenEvent("photon://remote-input", (payload) => {
    const clean = {
      peerEndpointId: payload?.peerEndpointId || null,
      mouse: Boolean(payload?.mouse),
      keyboard: Boolean(payload?.keyboard),
      gamepad: Boolean(payload?.gamepad),
      gamepadConnected: Boolean(payload?.gamepadConnected),
    };
    store.remoteInput = clean;
    if (clean.peerEndpointId) {
      store.remoteInputs[clean.peerEndpointId] = clean;
    }
    if (store.route === "dashboard" && store.mode === "host" && store.activeSessions.length > 0) {
      applyRemoteInput(clean);
    }
  });

  await listenEvent("photon://sidecar-warning", (message) => {
    showToast(`Sidecar warning: ${message}`, "error");
  });

  await listenEvent("photon://log", (entry) => {
    store.logs.push(entry);
    if (store.logs.length > 500) store.logs.shift();
    appendLogEntry(entry);
  });
}

async function bootstrap() {
  bindGlobalControls();
  updateNavIndicator();
  await subscribeBackendEvents();
  try {
    const logSnap = await api.getLogs();
    store.logs = logSnap.entries || [];
    store.logFilePath = logSnap.logFilePath || null;
  } catch {
    // Non-fatal.
  }
  try {
    const payload = await api.getBootstrap();
    store.identity = payload.identity;
    store.mode = payload.mode;
    store.settings = payload.settings;
    store.friends = payload.friends;
    store.friendRequests = payload.friendRequests;
    store.networkReady = payload.networkReady;
    store.activeSessions = payload.activeSessions || (payload.activeSession ? [payload.activeSession] : []);
    store.activeSession = store.activeSessions[0] || null;
  } catch (err) {
    showToast(String(err), "error");
  }
  updateTopbar();
  updateBadges();
  renderCurrentPage(true);

  // Prompt user to install missing Sunshine/Moonlight, Windows ViGEmBus, or Linux KMS permission on startup.
  try {
    const depStatus = await api.getDependencyStatus();
    store.depStatus = depStatus;
    const isWindows = /Win/i.test(navigator.platform || navigator.userAgent || "");
    const needWinGamepad = isWindows && depStatus.gamepadSupported && !depStatus.gamepadInstalled;
    const isLinux =
      depStatus.platformId &&
      depStatus.platformId !== "windows" &&
      depStatus.platformId !== "macos";
    const isNativeLinuxSunshine =
      isLinux &&
      Boolean(depStatus.sunshineInstalled) &&
      !(depStatus.sunshinePath || "").startsWith("flatpak:");
    const isVmGpu = (depStatus.recommendedLinuxCaptureReason || "").includes("VM virtual GPU");
    const needLinuxKms = isNativeLinuxSunshine && !isVmGpu && !depStatus.sunshineKmsReady;
    if (
      !depStatus.sunshineInstalled ||
      !depStatus.moonlightInstalled ||
      needWinGamepad ||
      needLinuxKms
    ) {
      openSetupModal(depStatus, (updated) => {
        store.depStatus = updated;
        updateTopbar();
        if (store.route === "dashboard" || store.route === "settings") {
          renderCurrentPage(false);
        }
      });
    }
  } catch {
    // Non-fatal; user can still check from Settings.
  }

  // Check once on startup if standalone SunshineService is blocking Photon's ports.
  try {
    store.portConflict = await api.checkPortConflict();
    if (store.portConflict && store.route === "dashboard") {
      renderCurrentPage(false);
    }
  } catch {
    // Non-fatal.
  }

  // Silently check GitHub Releases for updates once on startup.
  try {
    const info = await api.checkForUpdates();
    store.updateInfo = info;
    if (info?.updateAvailable) {
      document.getElementById("update-nav-dot")?.classList.remove("hidden");
      showToast(`Photon v${info.latestVersion} is available in Settings → Updates.`, "success");
    }
  } catch {
    // Offline or no published release yet — ignore quietly.
  }
}

bootstrap();

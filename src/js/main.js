import { api, listenEvent } from "./api.js";
import { openSessionModal } from "./components/session-modal.js";
import { renderDashboard } from "./pages/dashboard.js";
import { renderFriends } from "./pages/friends.js";
import { renderSettings } from "./pages/settings.js";
import { attachCardSpotlight, shortId, showToast, store } from "./state.js";

const pageRoot = document.getElementById("page-root");
const ROUTE_INDEX = { dashboard: 0, friends: 1, settings: 2 };

function updateTopbar() {
  const usernameEl = document.getElementById("topbar-username");
  const sidebarIdEl = document.getElementById("sidebar-endpoint-id");
  const networkBadge = document.getElementById("network-badge");
  const networkBadgeText = document.getElementById("network-badge-text");
  const modeToggle = document.getElementById("mode-toggle");
  const clientBtn = document.getElementById("mode-client-btn");
  const hostBtn = document.getElementById("mode-host-btn");

  if (usernameEl) usernameEl.textContent = store.identity.username || "Unnamed PC";
  if (sidebarIdEl) {
    sidebarIdEl.textContent = shortId(store.identity.endpointId);
    sidebarIdEl.title = store.identity.endpointId || "";
  }
  if (networkBadge && networkBadgeText) {
    networkBadgeText.textContent = store.networkReady ? "P2P Online" : "Starting P2P…";
    networkBadge.className = store.networkReady ? "badge badge-online" : "badge badge-muted";
  }

  modeToggle?.setAttribute("data-active", store.mode);
  clientBtn?.classList.toggle("active", store.mode === "client");
  hostBtn?.classList.toggle("active", store.mode === "host");
  document.body.dataset.mode = store.mode;
}

function updateNavIndicator() {
  const indicator = document.getElementById("nav-indicator");
  if (!indicator) return;
  const idx = ROUTE_INDEX[store.route] ?? 0;
  // Each nav button is 42px tall with a 6px gap.
  indicator.style.transform = `translateY(${idx * 48}px)`;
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
  const ctx = { navigate, rerender: () => renderCurrentPage(false), updateTopbar, updateBadges };

  if (animate) {
    pageRoot.classList.remove("page-enter");
    // Trigger reflow to restart entrance animation cleanly.
    void pageRoot.offsetWidth;
    pageRoot.classList.add("page-enter");
  }

  if (store.route === "friends") {
    renderFriends(pageRoot, ctx);
    attachCardSpotlight(pageRoot);
  } else if (store.route === "settings") {
    try {
      store.audioApps = await api.listAudioApps();
    } catch {
      store.audioApps = [];
    }
    renderSettings(pageRoot, ctx);
    attachCardSpotlight(pageRoot);
  } else {
    renderDashboard(pageRoot, ctx);
  }
}

function bindGlobalControls() {
  document.querySelectorAll(".nav-item").forEach((btn) => {
    btn.addEventListener("click", () => {
      navigate(btn.getAttribute("data-route"));
    });
  });

  document.querySelectorAll(".mode-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const nextMode = btn.getAttribute("data-mode");
      if (nextMode === store.mode) return;
      try {
        store.mode = await api.setMode(nextMode);
        updateTopbar();
        renderCurrentPage(false);
        showToast(
          `Switched to ${store.mode === "host" ? "Host (Purple)" : "Client (Emerald)"} mode.`,
          "success"
        );
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });

  const copyBtn = document.getElementById("copy-code-btn");
  const copyLabel = copyBtn?.querySelector(".copy-label");
  copyBtn?.addEventListener("click", async () => {
    const code = store.identity.endpointId;
    if (!code) {
      showToast("EndpointId is not ready yet.", "error");
      return;
    }
    try {
      await navigator.clipboard.writeText(code);
      copyBtn.classList.add("copied");
      if (copyLabel) copyLabel.textContent = "Copied!";
      showToast("Friend Code (EndpointId) copied!", "success");
      window.setTimeout(() => {
        copyBtn.classList.remove("copied");
        if (copyLabel) copyLabel.textContent = "Copy Friend Code";
      }, 1700);
    } catch {
      window.prompt("Copy your Friend Code (EndpointId):", code);
    }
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
    showToast(`Friend request from ${req.username}!`, "success");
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
    showToast(`${friend.username} accepted your friend request!`, "success");
    if (store.route === "dashboard" || store.route === "friends") {
      renderCurrentPage(false);
    }
  });

  await listenEvent("photon://session-request", (prompt) => {
    openSessionModal(prompt);
  });

  await listenEvent("photon://session-state", (session) => {
    store.activeSession = session || null;
    if (store.route === "dashboard") {
      renderCurrentPage(false);
    }
  });

  await listenEvent("photon://sidecar-warning", (message) => {
    showToast(`Sidecar warning: ${message}`, "error");
  });
}

async function bootstrap() {
  bindGlobalControls();
  updateNavIndicator();
  await subscribeBackendEvents();
  try {
    const payload = await api.getBootstrap();
    store.identity = payload.identity;
    store.mode = payload.mode;
    store.settings = payload.settings;
    store.friends = payload.friends;
    store.friendRequests = payload.friendRequests;
    store.networkReady = payload.networkReady;
    store.activeSession = payload.activeSession || null;
  } catch (err) {
    showToast(String(err), "error");
  }
  updateTopbar();
  updateBadges();
  renderCurrentPage(true);
}

bootstrap();

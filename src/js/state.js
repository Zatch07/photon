// Minimal reactive in-memory state store synchronized with SQLite via Tauri IPC.
function loadLastPeer() {
  try {
    const raw = window.localStorage.getItem("photon.lastPeer");
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return parsed?.endpointId ? parsed : null;
  } catch {
    return null;
  }
}

export function saveLastPeer(endpointId, username) {
  store.lastPeer = endpointId ? { endpointId, username: username || endpointId } : null;
  try {
    if (store.lastPeer) {
      window.localStorage.setItem("photon.lastPeer", JSON.stringify(store.lastPeer));
    }
  } catch {
    // Non-fatal.
  }
}

export const EMPTY_TELEMETRY = {
  connected: false,
  pathKind: "unknown",
  rttMs: null,
  txMbps: 0,
  rxMbps: 0,
  relayUrl: null,
};

export const store = {
  route: "dashboard",
  identity: { endpointId: "", username: "" },
  mode: "client",
  networkReady: false,
  settings: {
    username: "",
    customRelayUrl: null,
    streaming: {
      bitrateKbps: 20000,
      resolution: { width: 1920, height: 1080 },
      fps: 60,
    },
    excludedAudioApps: [],
    defaultMode: "client",
    maxHostSessions: null,
    gamepadMode: "auto",
    linuxCapture: "smart",
    clientMouseMode: "desktop",
    hostEncoder: "smart",
  },
  friends: [],
  friendRequests: [],
  audioApps: [],
  depStatus: null,
  activeSession: null,
  activeSessions: [],
  pendingSession: null,
  remoteInput: { mouse: false, keyboard: false, gamepad: false, gamepadConnected: false },
  remoteInputs: {},
  telemetry: { ...EMPTY_TELEMETRY },
  telemetryByPeer: {},
  chatMessages: [],
  lastPeer: loadLastPeer(),
  portConflict: null,
  updateInfo: null,
  logs: [],
  logFilePath: null,
  logFilter: "all",
};

export function shortId(id) {
  if (!id || id.length <= 16) return id || "—";
  return `${id.slice(0, 8)}…${id.slice(-6)}`;
}

export function escapeHtml(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

export async function copyFriendCode() {
  const code = store.identity.endpointId;
  if (!code) {
    showToast("EndpointId is not ready yet.", "error");
    return false;
  }
  try {
    await navigator.clipboard.writeText(code);
    showToast("Friend Code copied to clipboard.", "success");
    return true;
  } catch {
    window.prompt("Copy your Friend Code (EndpointId):", code);
    return false;
  }
}

export function showToast(message, kind = "info") {
  const container = document.getElementById("toast-container");
  if (!container) return;

  const toast = document.createElement("div");
  toast.className = `toast ${kind}`;
  toast.textContent = message;
  container.appendChild(toast);

  window.setTimeout(() => {
    toast.classList.add("leaving");
    window.setTimeout(() => toast.remove(), 160);
  }, 3000);
}

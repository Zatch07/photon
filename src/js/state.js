// Minimal reactive in-memory state store synchronized with SQLite via Tauri IPC.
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
  },
  friends: [],
  friendRequests: [],
  audioApps: [],
  activeSession: null,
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

/** Attaches cursor-reactive specular lens glint coordinates to liquid glass surfaces. */
export function attachCardSpotlight(root) {
  root.querySelectorAll(".hero-card, .card, .friend-card, .empty-state").forEach((panel) => {
    panel.addEventListener("pointermove", (e) => {
      const rect = panel.getBoundingClientRect();
      panel.style.setProperty("--mx", `${e.clientX - rect.left}px`);
      panel.style.setProperty("--my", `${e.clientY - rect.top}px`);
    });
  });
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
    window.setTimeout(() => toast.remove(), 240);
  }, 3200);
}

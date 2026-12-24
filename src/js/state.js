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

/** Attaches mouse-tracking specular spotlight coordinates to glass cards. */
export function attachCardSpotlight(root) {
  root.querySelectorAll(".friend-card").forEach((card) => {
    card.addEventListener("pointermove", (e) => {
      const rect = card.getBoundingClientRect();
      card.style.setProperty("--mx", `${e.clientX - rect.left}px`);
      card.style.setProperty("--my", `${e.clientY - rect.top}px`);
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

import { api } from "../api.js";
import { escapeHtml, showToast, store } from "../state.js";

const FILTERS = [
  { id: "all", label: "All" },
  { id: "warn", label: "Warnings & Errors" },
  { id: "net", label: "Network" },
  { id: "sunshine", label: "Sunshine" },
  { id: "moonlight", label: "Moonlight" },
];

function matchesFilter(entry, filter) {
  const target = (entry.target || "").toLowerCase();
  const level = (entry.level || "").toUpperCase();
  switch (filter) {
    case "warn":
      return level === "WARN" || level === "ERROR";
    case "net":
      return target.startsWith("net");
    case "sunshine":
      return target.includes("sunshine");
    case "moonlight":
      return target.includes("moonlight");
    default:
      return true;
  }
}

function formatLine(entry) {
  return `[${entry.timestamp}] ${entry.level.padEnd(5)} [${entry.target}] ${entry.message}`;
}

/**
 * Live diagnostic console showing Photon, iroh, Sunshine, and Moonlight logs.
 */
export function renderLogs(root, { rerender }) {
  const filtered = store.logs.filter((e) => matchesFilter(e, store.logFilter));

  root.innerHTML = `
    <div class="page-header">
      <div>
        <h1 class="page-title">Logs</h1>
        <p class="page-subtitle">
          Live events from Photon, iroh QUIC, Sunshine, and Moonlight
          ${store.logFilePath ? `· <span class="mono selectable">${escapeHtml(store.logFilePath)}</span>` : ""}
        </p>
      </div>
      <div style="display: flex; gap: 8px;">
        <button id="copy-logs-btn" class="btn btn-secondary btn-sm" type="button">Copy All Logs</button>
        <button id="clear-logs-btn" class="btn btn-ghost btn-sm" type="button">Clear</button>
      </div>
    </div>

    <div class="log-filters">
      ${FILTERS.map(
        (f) => `
          <button
            class="btn btn-sm ${store.logFilter === f.id ? "btn-primary" : "btn-ghost"} log-filter-btn"
            type="button"
            data-filter="${f.id}"
          >
            ${f.label}
          </button>
        `
      ).join("")}
    </div>

    <div id="log-viewer" class="log-viewer mono selectable">
      ${
        filtered.length === 0
          ? `<div class="log-empty">No matching log entries yet.</div>`
          : filtered.map((e) => renderLogRow(e)).join("")
      }
    </div>
  `;

  const viewer = root.querySelector("#log-viewer");
  if (viewer) {
    viewer.scrollTop = viewer.scrollHeight;
  }

  root.querySelectorAll(".log-filter-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      store.logFilter = btn.getAttribute("data-filter") || "all";
      rerender();
    });
  });

  root.querySelector("#copy-logs-btn")?.addEventListener("click", async () => {
    const text = filtered.map(formatLine).join("\n");
    if (!text) {
      showToast("No logs to copy.");
      return;
    }
    try {
      await navigator.clipboard.writeText(text);
      showToast(`Copied ${filtered.length} log lines.`, "success");
    } catch {
      window.prompt("Copy logs:", text);
    }
  });

  root.querySelector("#clear-logs-btn")?.addEventListener("click", async () => {
    try {
      await api.clearLogs();
      store.logs = [];
      rerender();
      showToast("Logs cleared.");
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

export function appendLogEntry(entry) {
  const viewer = document.getElementById("log-viewer");
  if (!viewer || store.route !== "logs") return;
  if (!matchesFilter(entry, store.logFilter)) return;

  const empty = viewer.querySelector(".log-empty");
  if (empty) empty.remove();

  const atBottom = viewer.scrollHeight - viewer.scrollTop - viewer.clientHeight < 48;
  viewer.insertAdjacentHTML("beforeend", renderLogRow(entry));
  if (atBottom) {
    viewer.scrollTop = viewer.scrollHeight;
  }
}

function renderLogRow(entry) {
  const lvl = (entry.level || "INFO").toUpperCase();
  const lvlClass =
    lvl === "ERROR"
      ? "log-error"
      : lvl === "WARN"
        ? "log-warn"
        : lvl === "DEBUG"
          ? "log-debug"
          : "log-info";

  return `<div class="log-row"><span class="log-ts">${escapeHtml(entry.timestamp)}</span> <span class="log-lvl ${lvlClass}">${escapeHtml(lvl.padEnd(5))}</span> <span class="log-target">[${escapeHtml(entry.target)}]</span> <span class="log-msg">${escapeHtml(entry.message)}</span></div>`;
}

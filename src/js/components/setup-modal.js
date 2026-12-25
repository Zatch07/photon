import { api } from "../api.js";
import { escapeHtml, showToast } from "../state.js";

const DOWNLOAD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>`;

/**
 * Displays the guided Sunshine / Moonlight dependency installer modal whenever
 * either streaming engine is missing on the user's PC.
 */
export function openSetupModal(initialStatus, onUpdated) {
  const backdrop = document.getElementById("modal-root");
  if (!backdrop) return;

  const render = (status) => {
    const needGamepad = Boolean(status.gamepadSupported) && !status.gamepadInstalled;
    const missingAny =
      !status.sunshineInstalled || !status.moonlightInstalled || needGamepad;

    backdrop.innerHTML = `
      <div class="modal-card" style="max-width: 500px;">
        <div class="modal-head">
          <div class="modal-shield">${DOWNLOAD_ICON}</div>
          <div>
            <h2 id="session-modal-title" class="page-title" style="font-size: 17px;">
              ${missingAny ? "Install Streaming Engines & Gamepad Support" : "All Engines & Controllers Ready"}
            </h2>
            <p class="page-subtitle">
              Detected platform: <span class="mono">${escapeHtml(status.platformLabel)}</span>
            </p>
          </div>
        </div>

        <div class="list">
          <div class="list-item">
            <div class="list-item-info">
              <span class="list-item-title">Sunshine (Host Engine)</span>
              <span class="list-item-sub mono">${escapeHtml(status.sunshinePath || "Not detected")}</span>
            </div>
            <span class="badge ${status.sunshineInstalled ? "badge-online" : ""}">
              ${status.sunshineInstalled ? "Installed" : "Missing"}
            </span>
          </div>

          <div class="list-item">
            <div class="list-item-info">
              <span class="list-item-title">Moonlight (Client Engine)</span>
              <span class="list-item-sub mono">${escapeHtml(status.moonlightPath || "Not detected")}</span>
            </div>
            <span class="badge ${status.moonlightInstalled ? "badge-online" : ""}">
              ${status.moonlightInstalled ? "Installed" : "Missing"}
            </span>
          </div>

          <div class="list-item">
            <div class="list-item-info">
              <span class="list-item-title">${escapeHtml(status.gamepadLabel || "Gamepad Support")}</span>
              <span class="list-item-sub">${escapeHtml(status.gamepadDetail || "Client controllers work automatically via SDL.")}</span>
            </div>
            <span class="badge ${status.gamepadInstalled ? "badge-online" : ""}">
              ${
                status.gamepadInstalled
                  ? "Ready"
                  : status.gamepadSupported
                    ? "Setup Needed"
                    : "Client Only"
              }
            </span>
          </div>
        </div>

        ${
          missingAny && status.installCommand
            ? `<div>
                 <div class="id-caption" style="margin-bottom: 5px;">Installer Command</div>
                 <div class="list-item mono selectable" style="font-size: 11px; word-break: break-all;">
                   ${escapeHtml(status.installCommand)}
                 </div>
               </div>`
            : ""
        }

        <div class="modal-actions" style="justify-content: space-between; width: 100%;">
          <button id="setup-recheck-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
          <div style="display: flex; gap: 8px;">
            <button id="setup-close-btn" class="btn btn-secondary btn-sm" type="button">
              ${missingAny ? "Later" : "Done"}
            </button>
            ${
              missingAny && status.autoInstallSupported
                ? `<button id="setup-install-btn" class="btn btn-primary btn-sm" type="button">Install Now</button>`
                : ""
            }
          </div>
        </div>
      </div>
    `;

    backdrop.classList.remove("hidden");

    const close = () => {
      backdrop.classList.add("hidden");
      backdrop.innerHTML = "";
    };

    backdrop.querySelector("#setup-close-btn")?.addEventListener("click", close);

    backdrop.querySelector("#setup-recheck-btn")?.addEventListener("click", async () => {
      try {
        const refreshed = await api.getDependencyStatus();
        onUpdated?.(refreshed);
        render(refreshed);
        if (
          refreshed.sunshineInstalled &&
          refreshed.moonlightInstalled &&
          (!refreshed.gamepadSupported || refreshed.gamepadInstalled)
        ) {
          showToast("Sunshine, Moonlight, and gamepad support are ready!", "success");
        }
      } catch (err) {
        showToast(String(err), "error");
      }
    });

    backdrop.querySelector("#setup-install-btn")?.addEventListener("click", async (e) => {
      e.currentTarget.disabled = true;
      e.currentTarget.textContent = "Launching…";
      try {
        await api.installDependencies();
        showToast("Installer opened. Click Re-check once it finishes.", "success");
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        e.currentTarget.disabled = false;
        e.currentTarget.textContent = "Install Now";
      }
    });
  };

  render(initialStatus);
}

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
    const isWin = status.platformId === "windows";
    const needWinPatched = isWin && status.sunshineInstalled && !status.sunshinePatchedAudio;
    const isLinux =
      status.platformId && status.platformId !== "windows" && status.platformId !== "macos";
    const isNativeLinuxSunshine =
      isLinux &&
      Boolean(status.sunshineInstalled) &&
      !(status.sunshinePath || "").startsWith("flatpak:");
    const isVmGpu = (status.recommendedLinuxCaptureReason || "").includes("VM virtual GPU");
    const showKmsRow = isNativeLinuxSunshine && !isVmGpu;
    const needLinuxKms = showKmsRow && !status.sunshineKmsReady;
    const missingAny =
      !status.sunshineInstalled || !status.moonlightInstalled || needGamepad;
    const needsAction = missingAny || needLinuxKms;

    backdrop.innerHTML = `
      <div class="modal-card" style="max-width: 500px;">
        <div class="modal-head">
          <div class="modal-shield">${DOWNLOAD_ICON}</div>
          <div>
            <h2 id="session-modal-title" class="page-title" style="font-size: 17px;">
              ${
                missingAny
                  ? "Install Streaming Engines & Gamepad Support"
                  : needLinuxKms
                    ? "Grant KMS Capture Permission"
                    : "All Engines & Controllers Ready"
              }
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

          ${
            needWinPatched
              ? `<div class="list-item">
                   <div class="list-item-info">
                     <span class="list-item-title">Per-App Audio Mute (Forked Sunshine)</span>
                     <span class="list-item-sub">If you want specific app mute toggle to work in Photon, click Yes/Install to replace the older Sunshine with the forked version. Otherwise click Later to continue normally.</span>
                   </div>
                   <span class="badge">Optional</span>
                 </div>`
              : ""
          }

          ${
            showKmsRow
              ? `<div class="list-item">
                   <div class="list-item-info">
                     <span class="list-item-title">KMS Screen Capture (cap_sys_admin)</span>
                     <span class="list-item-sub">${
                       status.sunshineKmsReady
                         ? "Direct GPU capture enabled (smooth Hyprland / Wayland hosting)."
                         : "Needed so Hyprland/Wayland hosts don't freeze on a still image."
                     }</span>
                   </div>
                   <span class="badge ${status.sunshineKmsReady ? "badge-online" : ""}">
                     ${status.sunshineKmsReady ? "Ready" : "Setup Needed"}
                   </span>
                 </div>`
              : ""
          }
        </div>

        ${
          missingAny && status.installCommand
            ? `<div>
                 <div class="id-caption" style="margin-bottom: 5px;">Installer Command</div>
                 <div class="list-item mono selectable" style="font-size: 11px; word-break: break-all;">
                   ${escapeHtml(status.installCommand)}
                 </div>
               </div>`
            : needLinuxKms
              ? `<div>
                   <div class="id-caption" style="margin-bottom: 5px;">Runs in Your Terminal</div>
                   <div class="list-item mono selectable" style="font-size: 11px; word-break: break-all;">
                     sudo setcap cap_sys_admin+p "$(readlink -f "$(command -v sunshine)")"
                   </div>
                 </div>`
              : ""
        }

        <div class="modal-actions" style="justify-content: space-between; width: 100%;">
          <button id="setup-recheck-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
          <div style="display: flex; gap: 8px;">
            <button id="setup-close-btn" class="btn btn-secondary btn-sm" type="button">
              ${needsAction ? "Later" : "Done"}
            </button>
            ${
              needWinPatched
                ? `<button id="setup-patched-sunshine-btn" class="btn btn-secondary btn-sm" type="button">Install Forked Sunshine</button>`
                : ""
            }
            ${
              needLinuxKms && !missingAny
                ? `<button id="setup-kms-btn" class="btn btn-primary btn-sm" type="button">Grant in Terminal</button>`
                : ""
            }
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
        const rIsLinux =
          refreshed.platformId &&
          refreshed.platformId !== "windows" &&
          refreshed.platformId !== "macos";
        const rVm = (refreshed.recommendedLinuxCaptureReason || "").includes("VM virtual GPU");
        const rNeedKms =
          rIsLinux &&
          refreshed.sunshineInstalled &&
          !(refreshed.sunshinePath || "").startsWith("flatpak:") &&
          !rVm &&
          !refreshed.sunshineKmsReady;
        if (
          refreshed.sunshineInstalled &&
          refreshed.moonlightInstalled &&
          (!refreshed.gamepadSupported || refreshed.gamepadInstalled) &&
          !rNeedKms
        ) {
          showToast("Sunshine, Moonlight, gamepad, and KMS capture are ready!", "success");
        }
      } catch (err) {
        showToast(String(err), "error");
      }
    });

    backdrop.querySelector("#setup-patched-sunshine-btn")?.addEventListener("click", async (e) => {
      const btn = e.currentTarget;
      btn.disabled = true;
      btn.textContent = "Launching…";
      try {
        await api.installPatchedSunshine();
        showToast("PowerShell opened to uninstall old Sunshine and install the forked build. Click Re-check after.", "success");
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        btn.disabled = false;
        btn.textContent = "Install Forked Sunshine";
      }
    });

    backdrop.querySelector("#setup-kms-btn")?.addEventListener("click", async (e) => {
      const btn = e.currentTarget;
      btn.disabled = true;
      btn.textContent = "Opening…";
      try {
        const refreshed = await api.grantSunshineKms();
        onUpdated?.(refreshed);
        if (refreshed.sunshineKmsReady) {
          render(refreshed);
          showToast("KMS capture permission is already enabled!", "success");
        } else {
          showToast("Terminal opened. Enter your sudo password, then click Re-check.", "success");
        }
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        btn.disabled = false;
        btn.textContent = "Grant in Terminal";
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

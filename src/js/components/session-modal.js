import { api } from "../api.js";
import { escapeHtml, showToast } from "../state.js";

const SHIELD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/></svg>`;

/**
 * Renders the animated Host incoming SessionRequest approval modal.
 */
export function openSessionModal(prompt, onClose) {
  const backdrop = document.getElementById("modal-root");
  if (!backdrop) return;

  const perms = prompt.suggestedPermissions || {
    gamepad: true,
    mouse: true,
    keyboard: true,
  };
  const locked = Boolean(prompt.permissionsLocked);

  backdrop.innerHTML = `
    <div class="modal-card">
      <div class="modal-head">
        <div class="modal-shield">${SHIELD_ICON}</div>
        <div>
          <h2 id="session-modal-title" class="page-title" style="font-size: 19px;">Incoming Session Request</h2>
          <p class="page-subtitle">
            <strong>${escapeHtml(prompt.peerUsername)}</strong> wants to connect to this PC.
          </p>
        </div>
      </div>

      ${
        locked
          ? `<p class="card-desc" style="margin: 0; color: #fbbf24;">Another friend is already connected — sharing current input permissions so no one is kicked.</p>`
          : ""
      }

      <div class="list">
        <label class="checkbox-row">
          <input id="perm-gamepad" type="checkbox" ${perms.gamepad ? "checked" : ""} ${locked ? "disabled" : ""} />
          <span>Allow Gamepad input</span>
        </label>
        <label class="checkbox-row">
          <input id="perm-mouse" type="checkbox" ${perms.mouse ? "checked" : ""} ${locked ? "disabled" : ""} />
          <span>Allow Mouse input</span>
        </label>
        <label class="checkbox-row">
          <input id="perm-keyboard" type="checkbox" ${perms.keyboard ? "checked" : ""} ${locked ? "disabled" : ""} />
          <span>Allow Keyboard input</span>
        </label>
      </div>

      <div class="modal-actions">
        <button id="session-decline-btn" class="btn btn-danger" type="button">Decline</button>
        <button id="session-accept-btn" class="btn btn-primary" type="button">Accept Session</button>
      </div>
    </div>
  `;

  backdrop.classList.remove("hidden");

  const close = () => {
    backdrop.classList.add("hidden");
    backdrop.innerHTML = "";
    onClose?.();
  };

  const readPermissions = () => ({
    gamepad: Boolean(backdrop.querySelector("#perm-gamepad")?.checked),
    mouse: Boolean(backdrop.querySelector("#perm-mouse")?.checked),
    keyboard: Boolean(backdrop.querySelector("#perm-keyboard")?.checked),
  });

  const acceptBtn = backdrop.querySelector("#session-accept-btn");
  const declineBtn = backdrop.querySelector("#session-decline-btn");
  const setBusy = (busy, label) => {
    if (acceptBtn) {
      acceptBtn.disabled = busy;
      if (label) acceptBtn.textContent = label;
    }
    if (declineBtn) {
      declineBtn.disabled = busy;
    }
  };

  let handled = false;

  declineBtn?.addEventListener("click", async () => {
    if (handled) return;
    handled = true;
    setBusy(true);
    try {
      await api.respondSessionRequest(prompt.sessionId, false, readPermissions());
      showToast("Session request declined.");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      close();
    }
  });

  acceptBtn?.addEventListener("click", async () => {
    if (handled) return;
    handled = true;
    setBusy(true, "Starting Sunshine…");
    try {
      await api.respondSessionRequest(prompt.sessionId, true, readPermissions());
      showToast("Session accepted! Waiting for friend…", "success");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      close();
    }
  });
}

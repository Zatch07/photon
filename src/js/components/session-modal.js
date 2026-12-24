import { api } from "../api.js";
import { escapeHtml, showToast } from "../state.js";

/**
 * Renders the Host incoming SessionRequest approval modal.
 * Wired to live `/stream-app/control/1` events in Phase 3.
 */
export function openSessionModal(prompt, onClose) {
  const backdrop = document.getElementById("modal-root");
  if (!backdrop) return;

  const perms = prompt.suggestedPermissions || {
    gamepad: true,
    mouse: true,
    keyboard: true,
  };

  backdrop.innerHTML = `
    <div class="modal-card">
      <div>
        <h2 id="session-modal-title" class="page-title">Incoming Session Request</h2>
        <p class="page-subtitle">
          <strong>${escapeHtml(prompt.peerUsername)}</strong> wants to connect to this PC.
        </p>
      </div>

      <div class="list">
        <label class="checkbox-row">
          <input id="perm-gamepad" type="checkbox" ${perms.gamepad ? "checked" : ""} />
          <span>Allow Gamepad input</span>
        </label>
        <label class="checkbox-row">
          <input id="perm-mouse" type="checkbox" ${perms.mouse ? "checked" : ""} />
          <span>Allow Mouse input</span>
        </label>
        <label class="checkbox-row">
          <input id="perm-keyboard" type="checkbox" ${perms.keyboard ? "checked" : ""} />
          <span>Allow Keyboard input</span>
        </label>
      </div>

      <div class="modal-actions">
        <button id="session-decline-btn" class="btn btn-danger" type="button">Decline</button>
        <button id="session-accept-btn" class="btn btn-primary" type="button">Accept</button>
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

  backdrop.querySelector("#session-decline-btn")?.addEventListener("click", async () => {
    try {
      await api.respondSessionRequest(prompt.sessionId, false, readPermissions());
      showToast("Session request declined.");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      close();
    }
  });

  backdrop.querySelector("#session-accept-btn")?.addEventListener("click", async () => {
    try {
      await api.respondSessionRequest(prompt.sessionId, true, readPermissions());
      showToast("Session accepted.");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      close();
    }
  });
}

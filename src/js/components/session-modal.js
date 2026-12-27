import { api } from "../api.js";
import { escapeHtml, showToast, store } from "../state.js";

const SHIELD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/></svg>`;

/**
 * Renders the animated Host incoming SessionRequest approval modal.
 */
export function openSessionModal(prompt, onClose) {
  const backdrop = document.getElementById("modal-root");
  if (!backdrop) return;

  const friend = store.friends.find((f) => f.endpointId === prompt.peerEndpointId);
  const perms = prompt.suggestedPermissions ||
    friend?.defaultPermissions || {
      gamepad: true,
      mouse: true,
      keyboard: true,
    };
  const locked = Boolean(prompt.permissionsLocked);
  const st = store.settings?.streaming || {};
  const presetText = `${st.resolution?.height || 1080}p · ${st.fps || 60} FPS · ${Math.round((st.bitrateKbps || 20000) / 1000)} Mbps`;
  const isMac =
    store.depStatus?.platformId === "macos" || /Mac/i.test(navigator.platform || navigator.userAgent || "");
  const blackholeMissing = isMac && !store.depStatus?.blackholeInstalled;

  backdrop.innerHTML = `
    <div class="modal-card">
      <div class="modal-head">
        <div class="modal-shield">${SHIELD_ICON}</div>
        <div>
          <h2 id="session-modal-title" class="page-title" style="font-size: 19px;">Incoming Session Request</h2>
          <p class="page-subtitle">
            <strong>${escapeHtml(prompt.peerUsername)}</strong> wants to connect to this PC.
          </p>
          <div style="display: flex; flex-wrap: wrap; gap: 6px; margin-top: 6px;">
            <span class="badge mono">${escapeHtml(presetText)}</span>
            ${locked ? `<span class="badge badge-accent">Shared with active session</span>` : ""}
          </div>
        </div>
      </div>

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
        ${
          locked
            ? `<div class="list-item-sub" style="padding: 2px 4px;">Permissions are shared with your current co-op session so Sunshine won't restart or disconnect anyone.</div>`
            : `<label class="checkbox-row" style="border-style: dashed;">
                 <input id="perm-remember" type="checkbox" />
                 <span>Remember these permissions for ${escapeHtml(prompt.peerUsername)}</span>
               </label>`
        }
      </div>

      <div class="audio-tip-box" style="margin-top: 12px; margin-bottom: 0;">
        <strong>Audio tip:</strong> In Discord / Vesktop, set <strong>Output Device</strong> to your real
        headphones/speakers (not <code>Default</code>) to avoid echo or missing voice chat while hosting.
      </div>

      ${
        isMac
          ? `<div class="audio-tip-box" id="modal-mac-audio-box" style="margin-top: 10px; margin-bottom: 0;">
               <div class="form-row" style="align-items: center; gap: 8px; margin-bottom: 6px;">
                 <label class="label" for="modal-mac-audio-mode" style="margin: 0; white-space: nowrap;">Audio Channel</label>
                 <select id="modal-mac-audio-mode" class="select" style="flex: 1;">
                   <option value="normal" ${(store.settings?.macosAudioMode || "normal") === "normal" ? "selected" : ""}>Normal (System Audio)</option>
                   <option value="blackhole" ${store.settings?.macosAudioMode === "blackhole" ? "selected" : ""} ${blackholeMissing ? "disabled" : ""}>BlackHole 2ch${blackholeMissing ? " (not installed)" : " (Isolated)"}</option>
                 </select>
               </div>
               <div style="font-size: 12px;">
                 ${
                   blackholeMissing
                     ? `Using <strong>Normal</strong> audio. Install <strong>BlackHole 2ch</strong> if you want to mute a specific app (like Discord) for the stream.`
                     : `Pick <strong>BlackHole 2ch</strong> to isolate Discord (set Discord Output to real headphones &amp; macOS Output to a Multi-Output Device).`
                 }
               </div>
               ${
                 blackholeMissing
                   ? `<div style="display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px;">
                        <button id="modal-install-blackhole-btn" class="btn btn-primary btn-sm" type="button">Install BlackHole 2ch</button>
                        <button id="modal-recheck-blackhole-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
                      </div>`
                   : ""
               }
             </div>`
          : ""
      }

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

  backdrop.querySelector("#modal-mac-audio-mode")?.addEventListener("change", async (e) => {
    const mode = e.currentTarget.value === "blackhole" ? "blackhole" : "normal";
    try {
      store.settings = await api.updateSettings({ ...store.settings, macosAudioMode: mode });
      showToast(
        mode === "blackhole"
          ? "Using BlackHole 2ch audio channel for this host session."
          : "Using normal macOS system audio channel.",
        "success"
      );
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  backdrop.querySelector("#modal-install-blackhole-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.installBlackhole2ch();
      showToast("Opened Terminal to install BlackHole 2ch via Homebrew.", "success");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  backdrop.querySelector("#modal-recheck-blackhole-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.getDependencyStatus();
      const box = backdrop.querySelector("#modal-mac-audio-box");
      if (store.depStatus?.blackholeInstalled && box) {
        box.innerHTML = `<strong>macOS app muting:</strong> BlackHole 2ch detected.`;
        showToast("BlackHole 2ch detected!", "success");
      } else {
        showToast("BlackHole 2ch not detected yet. Finish installing in Terminal and click Re-check.");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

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
      if (store.pendingSession?.sessionId === prompt.sessionId) {
        store.pendingSession = null;
      }
      close();
    }
  });

  acceptBtn?.addEventListener("click", async () => {
    if (handled) return;
    handled = true;
    const permsToSend = readPermissions();
    const shouldRemember = Boolean(backdrop.querySelector("#perm-remember")?.checked);
    setBusy(true, "Starting Sunshine…");
    try {
      if (shouldRemember && prompt.peerEndpointId) {
        try {
          const updated = await api.updateFriendPermissions(
            prompt.peerEndpointId,
            permsToSend,
            Boolean(friend?.autoAccept)
          );
          const idx = store.friends.findIndex((f) => f.endpointId === updated.endpointId);
          if (idx >= 0) store.friends[idx] = updated;
        } catch {
          // Non-fatal: still accept the session.
        }
      }
      await api.respondSessionRequest(prompt.sessionId, true, permsToSend);
      showToast("Session accepted! Waiting for friend…", "success");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      if (store.pendingSession?.sessionId === prompt.sessionId) {
        store.pendingSession = null;
      }
      close();
    }
  });
}

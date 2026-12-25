import { api } from "../api.js";
import { copyFriendCode, escapeHtml, shortId, showToast, store } from "../state.js";

const REFRESH_ICON = `<svg class="btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>`;

const HOST_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/></svg>`;

const CLIENT_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>`;

const USERS_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" y1="8" x2="19" y2="14"/><line x1="22" y1="11" x2="16" y2="11"/></svg>`;

/**
 * Dashboard view: telemetry hero card, active session strip, and strict friends-only grid.
 */
export function renderDashboard(root, { navigate, rerender }) {
  const isHost = store.mode === "host";
  const sessions = Array.isArray(store.activeSessions) ? store.activeSessions : [];
  const connectedIds = new Set(sessions.map((s) => s.peerEndpointId));
  const onlineCount = store.friends.filter((f) => f.status === "online").length;

  const conflictBanner =
    sessions.length === 0 && store.portConflict
      ? `
        <section class="card conflict-banner" role="alert">
          <div class="conflict-banner-body">
            <div class="conflict-banner-title">Background Sunshine Conflict Detected</div>
            <p class="conflict-banner-desc">${escapeHtml(store.portConflict)}</p>
          </div>
          <div class="conflict-banner-actions">
            <button id="stop-conflict-btn" class="btn btn-danger btn-sm" type="button">
              Stop Background Sunshine
            </button>
          </div>
        </section>
      `
      : "";

  const activeSessionBanner =
    sessions.length > 0
      ? `
        ${
          sessions.length > 1
            ? `<div class="session-banner-top" style="margin-bottom: 10px;">
                 <span class="card-desc" style="margin: 0;"><strong>${sessions.length} / 4</strong> friends connected simultaneously</span>
                 <button id="disconnect-all-btn" class="btn btn-danger btn-sm" type="button">Disconnect All</button>
               </div>`
            : ""
        }
        ${sessions
          .map(
            (session) => `
          <section class="card session-banner">
            <div class="session-banner-top">
              <div class="session-banner-title">
                <span class="status-dot ${session.tunnelActive ? "online" : "offline"}" aria-hidden="true"></span>
                Connected to <strong>${escapeHtml(session.peerUsername)}</strong>
                <span class="badge ${session.tunnelActive ? "badge-online" : "badge-accent"}">
                  ${session.tunnelActive ? "QUIC Tunnel Live" : "Negotiating"}
                </span>
              </div>
              <button
                class="btn btn-danger btn-sm disconnect-peer-btn"
                type="button"
                data-endpoint-id="${escapeHtml(session.peerEndpointId)}"
              >
                Disconnect
              </button>
            </div>

            <div class="packet-flow" aria-hidden="true">
              <span class="flow-node">This PC</span>
              <div class="flow-line">
                <span class="flow-bead"></span>
                <span class="flow-bead"></span>
              </div>
              <span class="flow-node">iroh QUIC</span>
              <div class="flow-line">
                <span class="flow-bead"></span>
                <span class="flow-bead"></span>
              </div>
              <span class="flow-node">${escapeHtml(session.peerUsername)}</span>
            </div>

            <div class="session-banner-top" style="flex-wrap: wrap; gap: 10px;">
              <div class="card-desc mono" style="margin: 0; font-size: 11px;">
                TCP ${escapeHtml((session.tcpPorts || []).join(", "))}
                · UDP ${escapeHtml((session.udpPorts || []).join(", "))}
              </div>
              <div class="perm-pills">
                <span class="badge ${session.permissions?.gamepad ? "badge-online" : ""}">
                  Gamepad ${session.permissions?.gamepad ? "ON" : "OFF"}
                </span>
                <span class="badge ${session.permissions?.mouse ? "badge-online" : ""}">
                  Mouse ${session.permissions?.mouse ? "ON" : "OFF"}
                </span>
                <span class="badge ${session.permissions?.keyboard ? "badge-online" : ""}">
                  Keyboard ${session.permissions?.keyboard ? "ON" : "OFF"}
                </span>
              </div>
            </div>
          </section>
        `
          )
          .join("")}
      `
      : "";

  const friendsMarkup =
    store.friends.length === 0
      ? `
        <div class="empty-state">
          <div class="empty-icon" aria-hidden="true">${USERS_ICON}</div>
          <h3>No friends added yet</h3>
          <p>
            Photon is strictly friends-only and never scans for random PCs.
            Share your code or paste a friend's EndpointId to start private P2P streaming.
          </p>
          <div class="empty-actions">
            <button id="go-friends-btn" class="btn btn-primary" type="button">
              Add Your First Friend
            </button>
            <button id="empty-copy-btn" class="btn btn-ghost" type="button">
              Copy My Code
            </button>
          </div>
        </div>
      `
      : `
        <div class="friends-grid">
          ${store.friends
            .map((friend) => {
              const online = friend.status === "online";
              const isConnected = connectedIds.has(friend.endpointId);
              const canRequest = !isHost && online && sessions.length === 0;
              const label = isConnected
                ? "Connected"
                : isHost
                  ? online
                    ? sessions.length >= 4
                      ? "Host full (4/4)"
                      : "Waiting for request"
                    : "Offline"
                  : sessions.length > 0
                    ? "Session active"
                    : online
                      ? "Request Session"
                      : "Offline";
              return `
                <article class="friend-card" data-endpoint-id="${escapeHtml(friend.endpointId)}">
                  <div class="friend-card-top">
                    <div class="friend-name-row">
                      <span class="status-dot ${online ? "online" : "offline"}" aria-hidden="true"></span>
                      <span class="friend-name">${escapeHtml(friend.username)}</span>
                    </div>
                    <span class="status-label ${online ? "online" : "offline"}">
                      ${online ? "Online" : "Offline"}
                    </span>
                  </div>
                  <div class="friend-id selectable" title="${escapeHtml(friend.endpointId)}">
                    ${escapeHtml(shortId(friend.endpointId))}
                  </div>
                  <button
                    class="btn ${canRequest ? "btn-primary" : "btn-secondary"} btn-sm session-btn"
                    type="button"
                    data-endpoint-id="${escapeHtml(friend.endpointId)}"
                    ${canRequest ? "" : "disabled"}
                  >
                    ${label}
                  </button>
                </article>
              `;
            })
            .join("")}
        </div>
      `;

  root.innerHTML = `
    <div class="page-header">
      <div>
        <h1 class="page-title">Dashboard</h1>
        <p class="page-subtitle">Peer-to-peer streaming status and saved friends whitelist</p>
      </div>
      <button id="refresh-presence-btn" class="btn btn-secondary btn-sm" type="button" ${store.networkReady ? "" : "disabled"}>
        ${REFRESH_ICON}
        <span>Refresh Presence</span>
      </button>
    </div>

    <section class="hero-card">
      <div class="hero-left">
        <div class="hero-icon-box">${isHost ? HOST_ICON : CLIENT_ICON}</div>
        <div>
          <div class="hero-title-row">
            <h2 class="hero-title">${isHost ? "Ready to Host via Sunshine" : "Ready to Stream via Moonlight"}</h2>
          </div>
          <div class="telemetry-row">
            <span class="micro-badge">
              <span class="micro-dot ${store.networkReady ? "ok" : ""}" aria-hidden="true"></span>
              ${store.networkReady ? "QUIC Ready" : "QUIC Starting"}
            </span>
            ${
              isHost
                ? `<span class="micro-badge">
                     <span class="micro-dot ${store.sunshineState === "warm" ? "ok" : ""}" aria-hidden="true"></span>
                     ${
                       store.sunshineState === "warm"
                         ? "Sunshine Warm"
                         : store.sunshineState === "warming"
                           ? "Warming Sunshine…"
                           : "Sunshine Standby"
                     }
                   </span>`
                : `<span class="micro-badge">NAT: Direct</span>`
            }
            <span class="micro-badge">Whitelist Only</span>
            ${
              isHost
                ? `<span class="micro-badge">Co-op: ${sessions.length}/4</span>`
                : ""
            }
          </div>
        </div>
      </div>

      <div class="hero-stats">
        <div class="stat-block">
          <div class="stat-value ${onlineCount > 0 ? "online" : ""}">${onlineCount}</div>
          <div class="stat-label">Online</div>
        </div>
        <div class="stat-divider" aria-hidden="true"></div>
        <div class="stat-block">
          <div class="stat-value">${store.friends.length}</div>
          <div class="stat-label">Friends</div>
        </div>
      </div>
    </section>

    ${conflictBanner}
    ${activeSessionBanner}
    ${friendsMarkup}
  `;

  root.querySelector("#go-friends-btn")?.addEventListener("click", () => {
    navigate("friends");
  });

  root.querySelector("#empty-copy-btn")?.addEventListener("click", () => {
    copyFriendCode();
  });

  root.querySelector("#stop-conflict-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    btn.textContent = "Stopping…";
    try {
      store.portConflict = await api.stopConflictingSunshine();
      if (!store.portConflict) {
        showToast("Background Sunshine stopped. Ports are now ready for Photon.", "success");
      } else {
        showToast(store.portConflict, "error");
      }
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      btn.disabled = false;
      btn.textContent = "Stop Background Sunshine";
    }
  });

  root.querySelector("#disconnect-all-btn")?.addEventListener("click", async (e) => {
    e.currentTarget.disabled = true;
    try {
      await api.stopSession(null);
      store.activeSessions = [];
      store.activeSession = null;
      showToast("All sessions disconnected.");
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      e.currentTarget.disabled = false;
    }
  });

  root.querySelectorAll(".disconnect-peer-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const peerId = btn.getAttribute("data-endpoint-id");
      btn.disabled = true;
      try {
        await api.stopSession(peerId);
        store.activeSessions = (store.activeSessions || []).filter(
          (s) => s.peerEndpointId !== peerId
        );
        store.activeSession = store.activeSessions[0] || null;
        showToast("Friend disconnected.");
        rerender();
      } catch (err) {
        showToast(String(err), "error");
        btn.disabled = false;
      }
    });
  });

  root.querySelector("#refresh-presence-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    const label = btn.querySelector("span");
    btn.disabled = true;
    btn.classList.add("is-spinning");
    if (label) label.textContent = "Pinging…";
    try {
      store.friends = await api.refreshPresence();
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      btn.disabled = false;
      btn.classList.remove("is-spinning");
      if (label) label.textContent = "Refresh Presence";
    }
  });

  root.querySelectorAll(".session-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-endpoint-id");
      if (!endpointId) return;
      btn.disabled = true;
      btn.textContent = "Waiting…";
      try {
        const outcome = await api.sendSessionRequest(endpointId);
        if (outcome.accepted && outcome.session) {
          store.activeSessions = [outcome.session];
          store.activeSession = outcome.session;
          showToast("Session accepted. Local 127.0.0.1 QUIC tunnel active.", "success");
        } else {
          showToast(outcome.reason || "Session request declined.", "error");
        }
      } catch (err) {
        showToast(String(err), "error");
        try {
          store.portConflict = await api.checkPortConflict();
        } catch {
          // Ignore secondary check failure.
        }
      } finally {
        rerender();
      }
    });
  });
}

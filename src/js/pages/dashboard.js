import { api } from "../api.js";
import { escapeHtml, shortId, showToast, store } from "../state.js";

/**
 * Dashboard view: strictly displays ONLY permanently saved friends with live
 * Online/Offline presence dots, active session/tunnel banner, and SessionRequest action.
 */
export function renderDashboard(root, { navigate, rerender }) {
  const isHost = store.mode === "host";
  const actionLabel = isHost ? "Invite to Stream" : "Request Session";
  const session = store.activeSession;

  const activeSessionBanner = session
    ? `
      <section class="card session-banner">
        <div class="session-banner-top">
          <div>
            <div class="session-banner-title">
              <span class="status-dot ${session.tunnelActive ? "online" : "offline"}" aria-hidden="true"></span>
              Active Session with <strong>${escapeHtml(session.peerUsername)}</strong>
              <span class="badge ${session.tunnelActive ? "badge-online" : "badge-muted"}">
                ${session.tunnelActive ? "QUIC Tunnel Active" : "Waiting for Tunnel"}
              </span>
            </div>
            <div class="card-desc" style="margin: 6px 0 0;">
              TCP ports: ${escapeHtml((session.tcpPorts || []).join(", "))}
              · UDP datagrams: ${escapeHtml((session.udpPorts || []).join(", "))}
            </div>
            <div class="perm-pills">
              <span class="badge ${session.permissions?.gamepad ? "badge-online" : "badge-muted"}">
                Gamepad ${session.permissions?.gamepad ? "ON" : "OFF"}
              </span>
              <span class="badge ${session.permissions?.mouse ? "badge-online" : "badge-muted"}">
                Mouse ${session.permissions?.mouse ? "ON" : "OFF"}
              </span>
              <span class="badge ${session.permissions?.keyboard ? "badge-online" : "badge-muted"}">
                Keyboard ${session.permissions?.keyboard ? "ON" : "OFF"}
              </span>
            </div>
          </div>
          <button id="disconnect-session-btn" class="btn btn-danger btn-sm" type="button">
            Disconnect
          </button>
        </div>
      </section>
    `
    : "";

  const friendsMarkup =
    store.friends.length === 0
      ? `
        <div class="empty-state">
          <h3>No saved friends yet</h3>
          <p>
            Photon is strictly friends-only and never scans for random PCs.
            Share your Friend Code or paste a friend's EndpointId to connect.
          </p>
          <button id="go-friends-btn" class="btn btn-primary" type="button">
            Open Friends &amp; Requests
          </button>
        </div>
      `
      : `
        <div class="friends-grid">
          ${store.friends
            .map((friend) => {
              const online = friend.status === "online";
              const disabled = !online || Boolean(session);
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
                  <div class="friend-id mono" title="${escapeHtml(friend.endpointId)}">
                    ${escapeHtml(shortId(friend.endpointId))}
                  </div>
                  <button
                    class="btn ${!disabled ? "btn-primary" : "btn-secondary"} btn-sm session-btn"
                    type="button"
                    data-endpoint-id="${escapeHtml(friend.endpointId)}"
                    ${disabled ? "disabled" : ""}
                  >
                    ${session ? "Session in progress" : online ? actionLabel : "Waiting for peer online"}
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
        <p class="page-subtitle">
          Mode: <strong>${isHost ? "Host (Sunshine)" : "Client (Moonlight)"}</strong>
          · Saved friends only (${store.friends.length})
        </p>
      </div>
      <button id="refresh-presence-btn" class="btn btn-secondary btn-sm" type="button" ${store.networkReady ? "" : "disabled"}>
        Refresh Presence
      </button>
    </div>

    ${
      store.networkReady
        ? ""
        : `<div class="hint-box">
             <strong>Starting iroh P2P endpoint…</strong> Connecting to configured relay so friend requests and presence pings can run.
           </div>`
    }

    ${activeSessionBanner}
    ${friendsMarkup}
  `;

  root.querySelector("#go-friends-btn")?.addEventListener("click", () => {
    navigate("friends");
  });

  root.querySelector("#disconnect-session-btn")?.addEventListener("click", async (e) => {
    e.currentTarget.disabled = true;
    try {
      await api.stopSession();
      store.activeSession = null;
      showToast("Session disconnected.");
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      e.currentTarget.disabled = false;
    }
  });

  root.querySelector("#refresh-presence-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    btn.textContent = "Pinging…";
    try {
      store.friends = await api.refreshPresence();
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      btn.disabled = false;
      btn.textContent = "Refresh Presence";
    }
  });

  root.querySelectorAll(".session-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-endpoint-id");
      if (!endpointId) return;
      btn.disabled = true;
      btn.textContent = "Waiting for approval…";
      try {
        const outcome = await api.sendSessionRequest(endpointId);
        if (outcome.accepted && outcome.session) {
          store.activeSession = outcome.session;
          showToast("Session accepted! Local 127.0.0.1 QUIC tunnel is active.", "success");
        } else {
          showToast(outcome.reason || "Session request declined.", "error");
        }
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        rerender();
      }
    });
  });
}

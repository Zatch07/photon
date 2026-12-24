import { api } from "../api.js";
import { attachCardSpotlight, escapeHtml, shortId, showToast, store } from "../state.js";

const REFRESH_ICON = `<svg class="btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>`;

const ADD_FRIEND_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" y1="8" x2="19" y2="14"/><line x1="22" y1="11" x2="16" y2="11"/></svg>`;

/**
 * Dashboard view: Hero orbital P2P banner, animated active QUIC tunnel visualizer,
 * and strictly whitelisted saved friends grid with hover spotlight cards.
 */
export function renderDashboard(root, { navigate, rerender }) {
  const isHost = store.mode === "host";
  const actionLabel = isHost ? "Invite to Stream" : "Request Session";
  const session = store.activeSession;
  const onlineCount = store.friends.filter((f) => f.status === "online").length;

  const activeSessionBanner = session
    ? `
      <section class="card session-banner stagger" style="--i: 1">
        <div class="session-banner-top">
          <div class="session-banner-title">
            <span class="status-dot ${session.tunnelActive ? "online" : "offline"}" aria-hidden="true"></span>
            Connected to <strong>${escapeHtml(session.peerUsername)}</strong>
            <span class="badge ${session.tunnelActive ? "badge-online" : "badge-accent"}">
              ${session.tunnelActive ? "QUIC Tunnel Live" : "Negotiating Tunnel"}
            </span>
          </div>
          <button id="disconnect-session-btn" class="btn btn-danger btn-sm" type="button">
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
          <div class="card-desc" style="margin: 0;">
            TCP ${escapeHtml((session.tcpPorts || []).join(", "))}
            · UDP ${escapeHtml((session.udpPorts || []).join(", "))}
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
      </section>
    `
    : "";

  const friendsMarkup =
    store.friends.length === 0
      ? `
        <div class="empty-state stagger" style="--i: 2">
          <div class="radar-icon" aria-hidden="true">
            <div class="radar-wave"></div>
            <div class="radar-wave"></div>
            <div class="radar-wave"></div>
            <div class="radar-center">${ADD_FRIEND_ICON}</div>
          </div>
          <h3>Your private circle is empty</h3>
          <p>
            Photon is strictly friends-only and never scans for random PCs.
            Share your Friend Code or paste a friend's EndpointId to start low-latency P2P streaming.
          </p>
          <button id="go-friends-btn" class="btn btn-primary" type="button">
            Add Your First Friend
          </button>
        </div>
      `
      : `
        <div class="friends-grid">
          ${store.friends
            .map((friend, index) => {
              const online = friend.status === "online";
              const disabled = !online || Boolean(session);
              return `
                <article class="friend-card stagger" style="--i: ${index + 2}" data-endpoint-id="${escapeHtml(friend.endpointId)}">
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
        <p class="page-subtitle">Encrypted P2P control &amp; low-latency QUIC tunnel overview</p>
      </div>
      <button id="refresh-presence-btn" class="btn btn-secondary btn-sm" type="button" ${store.networkReady ? "" : "disabled"}>
        ${REFRESH_ICON}
        <span>Refresh Presence</span>
      </button>
    </div>

    <section class="hero-card stagger" style="--i: 0">
      <div class="hero-left">
        <div class="orbit-emblem" aria-hidden="true">
          <div class="orbit-ring"></div>
          <div class="orbit-ring-inner"></div>
          <div class="orbit-core"></div>
        </div>
        <div>
          <div class="hero-kicker">${isHost ? "Host Mode · Purple" : "Client Mode · Emerald"}</div>
          <div class="hero-title">${isHost ? "Ready to Host via Sunshine" : "Ready to Stream via Moonlight"}</div>
          <div class="hero-desc">
            ${
              store.networkReady
                ? "iroh QUIC relay & UDP hole-punching active · Friends-only whitelist enforced."
                : "Binding local iroh endpoint and connecting to relay servers…"
            }
          </div>
        </div>
      </div>

      <div class="hero-stats">
        <div class="stat-chip">
          <div class="stat-value online">${onlineCount}</div>
          <div class="stat-label">Online</div>
        </div>
        <div class="stat-chip">
          <div class="stat-value">${store.friends.length}</div>
          <div class="stat-label">Friends</div>
        </div>
      </div>
    </section>

    ${activeSessionBanner}
    ${friendsMarkup}
  `;

  attachCardSpotlight(root);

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

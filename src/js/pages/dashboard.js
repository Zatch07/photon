import { api } from "../api.js";
import { escapeHtml, shortId, showToast, store } from "../state.js";

/**
 * Dashboard view: strictly displays ONLY permanently saved friends.
 * Random network/LAN scanning is intentionally never performed.
 */
export function renderDashboard(root, { navigate }) {
  const isHost = store.mode === "host";
  const actionLabel = isHost ? "Invite to Stream" : "Request Session";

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
                    class="btn ${online ? "btn-primary" : "btn-secondary"} btn-sm session-btn"
                    type="button"
                    data-endpoint-id="${escapeHtml(friend.endpointId)}"
                    ${online ? "" : "disabled"}
                  >
                    ${online ? actionLabel : "Waiting for peer online"}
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
          · Showing saved friends only (${store.friends.length})
        </p>
      </div>
    </div>

    ${
      store.networkReady
        ? ""
        : `<div class="hint-box">
             <strong>Phase 1 Local Shell:</strong> Identity and friend storage are active.
             Live iroh Endpoint binding, friend request delivery, and Online/Offline presence pinging are scheduled for Phase 2.
           </div>`
    }

    ${friendsMarkup}
  `;

  root.querySelector("#go-friends-btn")?.addEventListener("click", () => {
    navigate("friends");
  });

  root.querySelectorAll(".session-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-endpoint-id");
      if (!endpointId) return;
      try {
        await api.sendSessionRequest(endpointId);
        showToast("Session request sent.");
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });
}

import { api } from "../api.js";
import { escapeHtml, shortId, showToast, store } from "../state.js";

/**
 * Dashboard view: strictly displays ONLY permanently saved friends with live
 * Online/Offline presence dots powered by iroh `/stream-app/control/1`.
 */
export function renderDashboard(root, { navigate, rerender }) {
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

    ${friendsMarkup}
  `;

  root.querySelector("#go-friends-btn")?.addEventListener("click", () => {
    navigate("friends");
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
      try {
        await api.sendSessionRequest(endpointId);
        showToast("Session request sent.");
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });
}

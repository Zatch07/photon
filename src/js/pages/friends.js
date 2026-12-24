import { api } from "../api.js";
import { escapeHtml, shortId, showToast, store } from "../state.js";

/**
 * Friends & Friend Requests page.
 * Allows pasting a friend's iroh EndpointId, managing pending incoming/outgoing
 * requests, and removing saved friends.
 */
export function renderFriends(root, { rerender, updateBadges }) {
  const incoming = store.friendRequests.filter((r) => r.direction === "incoming");
  const outgoing = store.friendRequests.filter((r) => r.direction === "outgoing");

  root.innerHTML = `
    <div class="page-header">
      <div>
        <h1 class="page-title">Friends &amp; Requests</h1>
        <p class="page-subtitle">
          Exchange permanent iroh EndpointIds to build your private streaming whitelist.
        </p>
      </div>
    </div>

    <section class="card">
      <h2 class="card-title">Add Friend by EndpointId</h2>
      <p class="card-desc">
        Paste your friend's code. An optional local nickname helps identify them before the Phase 2 handshake returns their username.
      </p>
      <form id="add-friend-form" class="form-row">
        <div class="field" style="flex: 2;">
          <label for="friend-endpoint-input">Friend EndpointId</label>
          <input
            id="friend-endpoint-input"
            class="input mono"
            type="text"
            placeholder="Paste 64-char hex EndpointId…"
            required
          />
        </div>
        <div class="field" style="flex: 1;">
          <label for="friend-alias-input">Optional nickname</label>
          <input
            id="friend-alias-input"
            class="input"
            type="text"
            placeholder="e.g. Alex's Rig"
            maxlength="48"
          />
        </div>
        <div style="display: flex; align-items: flex-end;">
          <button class="btn btn-primary" type="submit">Send Request</button>
        </div>
      </form>
    </section>

    <section class="card">
      <h2 class="card-title">Incoming Requests (${incoming.length})</h2>
      <p class="card-desc">Accepted peers are saved permanently to SQLite and appear on your Dashboard.</p>
      ${
        incoming.length === 0
          ? `<div class="list-item-sub">No incoming friend requests.</div>`
          : `<div class="list">
               ${incoming
                 .map(
                   (req) => `
                   <div class="list-item">
                     <div class="list-item-info">
                       <span class="list-item-title">${escapeHtml(req.username)}</span>
                       <span class="list-item-sub mono" title="${escapeHtml(req.endpointId)}">${escapeHtml(shortId(req.endpointId))}</span>
                     </div>
                     <div class="list-item-actions">
                       <button class="btn btn-primary btn-sm accept-req-btn" type="button" data-id="${escapeHtml(req.endpointId)}">Accept</button>
                       <button class="btn btn-danger btn-sm reject-req-btn" type="button" data-id="${escapeHtml(req.endpointId)}">Reject</button>
                     </div>
                   </div>`
                 )
                 .join("")}
             </div>`
      }
    </section>

    <section class="card">
      <h2 class="card-title">Outgoing Requests (${outgoing.length})</h2>
      <p class="card-desc">Requests queued locally (network transmission wired in Phase 2).</p>
      ${
        outgoing.length === 0
          ? `<div class="list-item-sub">No pending outgoing requests.</div>`
          : `<div class="list">
               ${outgoing
                 .map(
                   (req) => `
                   <div class="list-item">
                     <div class="list-item-info">
                       <span class="list-item-title">${escapeHtml(req.username)}</span>
                       <span class="list-item-sub mono" title="${escapeHtml(req.endpointId)}">${escapeHtml(shortId(req.endpointId))}</span>
                     </div>
                     <div class="list-item-actions">
                       <button class="btn btn-secondary btn-sm accept-req-btn" type="button" data-id="${escapeHtml(req.endpointId)}" title="Local Phase 1 test helper: move directly to saved friends">Mark Accepted</button>
                       <button class="btn btn-danger btn-sm reject-req-btn" type="button" data-id="${escapeHtml(req.endpointId)}">Cancel</button>
                     </div>
                   </div>`
                 )
                 .join("")}
             </div>`
      }
    </section>

    <section class="card">
      <h2 class="card-title">Saved Friends (${store.friends.length})</h2>
      <p class="card-desc">Only these peers can reach your Dashboard or request a stream.</p>
      ${
        store.friends.length === 0
          ? `<div class="list-item-sub">No saved friends yet.</div>`
          : `<div class="list">
               ${store.friends
                 .map(
                   (friend) => `
                   <div class="list-item">
                     <div class="list-item-info">
                       <span class="list-item-title">${escapeHtml(friend.username)}</span>
                       <span class="list-item-sub mono" title="${escapeHtml(friend.endpointId)}">${escapeHtml(shortId(friend.endpointId))}</span>
                     </div>
                     <div class="list-item-actions">
                       <button class="btn btn-danger btn-sm remove-friend-btn" type="button" data-id="${escapeHtml(friend.endpointId)}">Remove</button>
                     </div>
                   </div>`
                 )
                 .join("")}
             </div>`
      }
    </section>
  `;

  root.querySelector("#add-friend-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const idInput = root.querySelector("#friend-endpoint-input");
    const aliasInput = root.querySelector("#friend-alias-input");
    const endpointId = idInput.value.trim();
    const alias = aliasInput.value.trim();

    try {
      await api.sendFriendRequest(endpointId, alias);
      store.friendRequests = await api.listFriendRequests();
      updateBadges();
      showToast("Friend request saved (live P2P delivery in Phase 2).", "success");
      rerender();
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelectorAll(".accept-req-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      try {
        await api.acceptFriendRequest(endpointId);
        store.friends = await api.listFriends();
        store.friendRequests = await api.listFriendRequests();
        updateBadges();
        showToast("Friend saved permanently.", "success");
        rerender();
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });

  root.querySelectorAll(".reject-req-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      try {
        await api.rejectFriendRequest(endpointId);
        store.friendRequests = await api.listFriendRequests();
        updateBadges();
        showToast("Request removed.");
        rerender();
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });

  root.querySelectorAll(".remove-friend-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      try {
        await api.removeFriend(endpointId);
        store.friends = await api.listFriends();
        showToast("Friend removed from whitelist.");
        rerender();
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });
}

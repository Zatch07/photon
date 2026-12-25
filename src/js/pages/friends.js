import { api } from "../api.js";
import { escapeHtml, shortId, showToast, store } from "../state.js";

/**
 * Friends & Friend Requests page with staggered glass cards.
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
        Sends an encrypted FriendRequest directly over iroh. If your friend is offline, it stays queued here so you can retry anytime.
      </p>
      <form id="add-friend-form" class="form-row">
        <div class="field" style="flex: 2;">
          <label for="friend-endpoint-input">Friend EndpointId</label>
          <input
            id="friend-endpoint-input"
            class="input mono"
            type="text"
            placeholder="Paste friend's iroh EndpointId…"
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
      <p class="card-desc">Accepting saves the peer permanently and replies with FriendAccept over iroh.</p>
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
      <p class="card-desc">Waiting for your friend to accept. Retry delivery if they were offline when you sent it.</p>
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
                       <button class="btn btn-secondary btn-sm retry-req-btn" type="button" data-id="${escapeHtml(req.endpointId)}" ${store.networkReady ? "" : "disabled"}>Retry</button>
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
      <p class="card-desc">Only these peers can reach your Dashboard. Set default Host permissions or enable Trusted Auto-Accept per friend.</p>
      ${
        store.friends.length === 0
          ? `<div class="list-item-sub">No saved friends yet.</div>`
          : `<div class="list">
               ${store.friends
                 .map((friend) => {
                   const p = friend.defaultPermissions || { gamepad: true, mouse: true, keyboard: true };
                   return `
                   <div class="list-item friend-settings-row" data-friend-id="${escapeHtml(friend.endpointId)}">
                     <div class="friend-settings-top">
                       <div class="list-item-info">
                         <span class="list-item-title">${escapeHtml(friend.username)}</span>
                         <span class="list-item-sub mono" title="${escapeHtml(friend.endpointId)}">${escapeHtml(shortId(friend.endpointId))}</span>
                       </div>
                       <div class="list-item-actions">
                         <button class="btn btn-danger btn-sm remove-friend-btn" type="button" data-id="${escapeHtml(friend.endpointId)}">Remove</button>
                       </div>
                     </div>
                     <div class="friend-perms-row">
                       <button type="button" class="pill-btn perm-toggle ${p.gamepad ? "active" : ""}" data-id="${escapeHtml(friend.endpointId)}" data-perm="gamepad">Gamepad</button>
                       <button type="button" class="pill-btn perm-toggle ${p.mouse ? "active" : ""}" data-id="${escapeHtml(friend.endpointId)}" data-perm="mouse">Mouse</button>
                       <button type="button" class="pill-btn perm-toggle ${p.keyboard ? "active" : ""}" data-id="${escapeHtml(friend.endpointId)}" data-perm="keyboard">Keyboard</button>
                       <label class="auto-accept-label" title="Automatically accept incoming requests from this friend when in Host mode">
                         <input type="checkbox" class="auto-accept-toggle" data-id="${escapeHtml(friend.endpointId)}" ${friend.autoAccept ? "checked" : ""} />
                         <span>Trusted Auto-Accept</span>
                       </label>
                     </div>
                   </div>`;
                 })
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
      const result = await api.sendFriendRequest(endpointId, alias);
      store.friendRequests = await api.listFriendRequests();
      updateBadges();
      if (result.delivered) {
        showToast("Friend request delivered over iroh!", "success");
      } else {
        showToast(result.note || "Friend request saved locally.");
      }
      rerender();
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelectorAll(".retry-req-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      btn.disabled = true;
      try {
        await api.retryFriendRequest(endpointId);
        showToast("Friend request delivered!", "success");
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        btn.disabled = false;
      }
    });
  });

  root.querySelectorAll(".accept-req-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      try {
        await api.acceptFriendRequest(endpointId);
        store.friends = await api.listFriends();
        store.friendRequests = await api.listFriendRequests();
        updateBadges();
        showToast("Friend accepted and saved permanently.", "success");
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

  const persistFriendPrefs = async (endpointId, patch) => {
    const idx = store.friends.findIndex((f) => f.endpointId === endpointId);
    if (idx < 0) return;
    const current = store.friends[idx];
    const perms = {
      gamepad: current.defaultPermissions?.gamepad ?? true,
      mouse: current.defaultPermissions?.mouse ?? true,
      keyboard: current.defaultPermissions?.keyboard ?? true,
      ...(patch.permissions || {}),
    };
    const autoAccept =
      typeof patch.autoAccept === "boolean" ? patch.autoAccept : Boolean(current.autoAccept);
    try {
      const updated = await api.updateFriendPermissions(endpointId, perms, autoAccept);
      store.friends[idx] = updated;
      rerender();
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  root.querySelectorAll(".perm-toggle").forEach((btn) => {
    btn.addEventListener("click", () => {
      const endpointId = btn.getAttribute("data-id");
      const perm = btn.getAttribute("data-perm");
      const friend = store.friends.find((f) => f.endpointId === endpointId);
      if (!friend || !perm) return;
      const cur = friend.defaultPermissions?.[perm] ?? true;
      persistFriendPrefs(endpointId, { permissions: { [perm]: !cur } });
    });
  });

  root.querySelectorAll(".auto-accept-toggle").forEach((input) => {
    input.addEventListener("change", () => {
      const endpointId = input.getAttribute("data-id");
      if (!endpointId) return;
      persistFriendPrefs(endpointId, { autoAccept: input.checked });
      showToast(
        input.checked
          ? "Trusted Auto-Accept enabled for this friend."
          : "Trusted Auto-Accept disabled."
      );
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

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
                   <div class="list-item incoming-req-row" data-req-id="${escapeHtml(req.endpointId)}">
                     <div class="list-item-info">
                       <span class="list-item-title">${escapeHtml(req.username)}</span>
                       <span class="list-item-sub mono" title="${escapeHtml(req.endpointId)}">${escapeHtml(shortId(req.endpointId))}</span>
                     </div>
                     <div class="list-item-actions incoming-req-actions">
                       <input
                         class="input input-sm req-alias-input"
                         type="text"
                         maxlength="48"
                         placeholder="Nickname (optional)"
                         data-id="${escapeHtml(req.endpointId)}"
                         aria-label="Optional nickname for ${escapeHtml(req.username)}"
                       />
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
                   const sysName =
                     friend.nickname && friend.remoteUsername && friend.remoteUsername !== friend.nickname
                       ? `System: ${escapeHtml(friend.remoteUsername)} · `
                       : "";
                   return `
                   <div class="list-item friend-settings-row" data-friend-id="${escapeHtml(friend.endpointId)}">
                     <div class="friend-settings-top">
                       <div class="list-item-info">
                         <span class="list-item-title">${escapeHtml(friend.username)}</span>
                         <span class="list-item-sub mono" title="${escapeHtml(friend.endpointId)}">${sysName}${escapeHtml(shortId(friend.endpointId))}</span>
                       </div>
                       <div class="list-item-actions">
                         <input
                           class="input input-sm friend-nick-input"
                           type="text"
                           maxlength="48"
                           value="${escapeHtml(friend.nickname || "")}"
                           placeholder="${escapeHtml(friend.remoteUsername || "Custom nickname")}"
                           data-id="${escapeHtml(friend.endpointId)}"
                           aria-label="Nickname for ${escapeHtml(friend.username)}"
                         />
                         <button class="btn btn-secondary btn-sm save-nick-btn" type="button" data-id="${escapeHtml(friend.endpointId)}">Save</button>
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
                     <div class="friend-perms-row" style="margin-top: 6px; gap: 6px; flex-wrap: wrap;">
                       <span class="list-item-sub" style="margin-right: 2px;">Client Quality:</span>
                       <select class="select input-sm friend-prof-res" data-id="${escapeHtml(friend.endpointId)}" style="width: auto; min-width: 112px;">
                         <option value="" ${!friend.streamingProfile ? "selected" : ""}>Global default</option>
                         <option value="1280x720" ${friend.streamingProfile?.resolution?.height === 720 ? "selected" : ""}>720p</option>
                         <option value="1920x1080" ${friend.streamingProfile?.resolution?.height === 1080 ? "selected" : ""}>1080p</option>
                         <option value="2560x1440" ${friend.streamingProfile?.resolution?.height === 1440 ? "selected" : ""}>1440p</option>
                       </select>
                       <select class="select input-sm friend-prof-fps" data-id="${escapeHtml(friend.endpointId)}" style="width: auto; min-width: 82px;">
                         <option value="30" ${(friend.streamingProfile?.fps || 60) === 30 ? "selected" : ""}>30 FPS</option>
                         <option value="60" ${(friend.streamingProfile?.fps || 60) === 60 ? "selected" : ""}>60 FPS</option>
                         <option value="120" ${(friend.streamingProfile?.fps || 60) === 120 ? "selected" : ""}>120 FPS</option>
                       </select>
                       <select class="select input-sm friend-prof-bps" data-id="${escapeHtml(friend.endpointId)}" style="width: auto; min-width: 92px;">
                         <option value="10000" ${(friend.streamingProfile?.bitrateKbps || 20000) === 10000 ? "selected" : ""}>10 Mbps</option>
                         <option value="15000" ${(friend.streamingProfile?.bitrateKbps || 20000) === 15000 ? "selected" : ""}>15 Mbps</option>
                         <option value="20000" ${(friend.streamingProfile?.bitrateKbps || 20000) === 20000 ? "selected" : ""}>20 Mbps</option>
                         <option value="40000" ${(friend.streamingProfile?.bitrateKbps || 20000) === 40000 ? "selected" : ""}>40 Mbps</option>
                       </select>
                       <button class="btn btn-secondary btn-sm save-prof-btn" type="button" data-id="${escapeHtml(friend.endpointId)}">Save Quality</button>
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
      const aliasInput = btn
        .closest(".incoming-req-row")
        ?.querySelector(".req-alias-input");
      const alias = aliasInput?.value.trim() || null;
      try {
        await api.acceptFriendRequest(endpointId, alias);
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

  root.querySelectorAll(".save-nick-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      const input = btn
        .closest(".friend-settings-row")
        ?.querySelector(".friend-nick-input");
      if (!endpointId || !input) return;
      const nick = input.value.trim();
      btn.disabled = true;
      try {
        const updated = await api.updateFriendNickname(endpointId, nick || null);
        const idx = store.friends.findIndex((f) => f.endpointId === updated.endpointId);
        if (idx >= 0) store.friends[idx] = updated;
        showToast(nick ? `Nickname saved as "${nick}".` : "Nickname cleared (using system name).", "success");
        rerender();
      } catch (err) {
        showToast(String(err), "error");
        btn.disabled = false;
      }
    });
  });

  root.querySelectorAll(".friend-nick-input").forEach((input) => {
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        input.closest(".friend-settings-row")?.querySelector(".save-nick-btn")?.click();
      }
    });
  });

  root.querySelectorAll(".save-prof-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-id");
      const row = btn.closest(".friend-settings-row");
      const resVal = row?.querySelector(".friend-prof-res")?.value || "";
      const fps = Number(row?.querySelector(".friend-prof-fps")?.value) || 60;
      const bitrateKbps = Number(row?.querySelector(".friend-prof-bps")?.value) || 20000;
      if (!endpointId) return;
      btn.disabled = true;
      try {
        let profile = null;
        if (resVal) {
          const [w, h] = resVal.split("x").map(Number);
          profile = { bitrateKbps, resolution: { width: w, height: h }, fps };
        }
        const updated = await api.updateFriendStreamingProfile(endpointId, profile);
        const idx = store.friends.findIndex((f) => f.endpointId === updated.endpointId);
        if (idx >= 0) store.friends[idx] = updated;
        showToast(
          profile
            ? `Saved ${profile.resolution.height}p · ${fps} FPS · ${Math.round(bitrateKbps / 1000)} Mbps for ${updated.username}.`
            : `Reset ${updated.username} to global default quality.`,
          "success"
        );
        rerender();
      } catch (err) {
        showToast(String(err), "error");
        btn.disabled = false;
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

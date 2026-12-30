import { api } from "../api.js";
import { inputCheckMarkup, mountInputCheck } from "../components/input-check.js";
import { openSessionModal } from "../components/session-modal.js";
import { openSetupModal } from "../components/setup-modal.js";
import { copyFriendCode, EMPTY_TELEMETRY, escapeHtml, saveLastPeer, shortId, showToast, store } from "../state.js";

const REFRESH_ICON = `<svg class="btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>`;

const HOST_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/></svg>`;

const CLIENT_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>`;

const USERS_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" y1="8" x2="19" y2="14"/><line x1="22" y1="11" x2="16" y2="11"/></svg>`;

const RES_PRESETS = [
  { label: "720p", width: 1280, height: 720 },
  { label: "1080p", width: 1920, height: 1080 },
  { label: "1440p", width: 2560, height: 1440 },
];
const FPS_PRESETS = [30, 60, 120];
const BITRATE_PRESETS = [10000, 20000, 40000];

function formatPathLabel(telemetry) {
  if (!telemetry?.connected) return "NAT: Auto";
  if (telemetry.pathKind === "direct") return "Direct UDP";
  if (telemetry.pathKind === "relay") return "Relayed";
  return "Connected";
}

function latencyTier(ms) {
  if (typeof ms !== "number") return "";
  if (ms < 35) return "good";
  if (ms < 85) return "ok";
  return "high";
}

function positionPillThumb(groupEl, instant = false) {
  if (!groupEl) return;
  const thumb = groupEl.querySelector(".pill-thumb");
  const active = groupEl.querySelector(".pill-btn.active");
  if (!thumb || !active) return;
  if (instant) {
    thumb.style.transition = "none";
  }
  thumb.style.width = `${active.offsetWidth}px`;
  thumb.style.transform = `translateX(${active.offsetLeft - 3}px)`;
  if (instant) {
    void thumb.offsetWidth;
    thumb.style.transition = "";
  }
}

function chatMessageMarkup(msg) {
  return `
    <div class="chat-row ${msg.fromSelf ? "is-self" : ""}">
      <div class="chat-meta">
        <span class="chat-sender">${escapeHtml(msg.fromSelf ? "You" : msg.sender)}</span>
        <span class="chat-text selectable">${escapeHtml(msg.text)}</span>
      </div>
      <button type="button" class="btn btn-ghost btn-sm chat-copy-btn" data-text="${escapeHtml(msg.text)}" title="Copy message">Copy</button>
    </div>
  `;
}

/**
 * Updates live RTT, path type (Direct UDP / Relayed), and throughput badges in-place.
 */
export function updateTelemetryUI(telemetry) {
  const heroPath = document.getElementById("hero-path-badge");
  const pathLabel = formatPathLabel(telemetry);
  if (heroPath) {
    heroPath.textContent = pathLabel;
    heroPath.classList.toggle("is-direct", telemetry?.connected && telemetry.pathKind === "direct");
    heroPath.classList.toggle("is-relay", telemetry?.connected && telemetry.pathKind === "relay");
  }

  const peerId = telemetry?.peerEndpointId;
  const scope = peerId
    ? Array.from(document.querySelectorAll(".session-banner")).find(
        (el) => el.getAttribute("data-peer-id") === peerId
      )
    : document.querySelector(".session-banner");
  if (!scope) return;

  const sessionPath = scope.querySelector(".js-session-path");
  const rttEl = scope.querySelector(".js-session-rtt");
  const rateEl = scope.querySelector(".js-session-rate");

  if (sessionPath) {
    sessionPath.textContent = pathLabel;
    sessionPath.className = `badge js-session-path ${
      telemetry?.pathKind === "direct"
        ? "badge-online"
        : telemetry?.pathKind === "relay"
          ? "badge-warn"
          : ""
    }`;
  }
  if (rttEl) {
    rttEl.textContent =
      telemetry?.connected && typeof telemetry.rttMs === "number" ? `${telemetry.rttMs} ms` : "— ms";
  }
  if (rateEl) {
    rateEl.textContent = telemetry?.connected
      ? `↓ ${telemetry.rxMbps.toFixed(1)} · ↑ ${telemetry.txMbps.toFixed(1)} Mbps`
      : "↓ 0.0 · ↑ 0.0 Mbps";
  }
}

/**
 * Appends a single incoming/outgoing quick chat message to the active Dashboard chat log.
 */
export function appendChatMessage(msg) {
  const log = document.getElementById("chat-log");
  if (!log) return;
  const empty = log.querySelector(".chat-empty");
  if (empty) empty.remove();

  const wrapper = document.createElement("div");
  wrapper.innerHTML = chatMessageMarkup(msg);
  const row = wrapper.firstElementChild;
  if (!row) return;
  row.querySelector(".chat-copy-btn")?.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(msg.text);
      showToast("Copied message to clipboard.", "success");
    } catch {
      window.prompt("Copy message:", msg.text);
    }
  });
  log.appendChild(row);
  log.scrollTop = log.scrollHeight;
}

/**
 * Dashboard view: telemetry hero card, quick presets, active session strip + quick chat, and friends grid.
 */
export function renderDashboard(root, { navigate, rerender }) {
  const isHost = store.mode === "host";
  const sessions = store.activeSessions?.length
    ? store.activeSessions
    : store.activeSession
      ? [store.activeSession]
      : [];
  const session = sessions[0] || null;
  const hasAnySession = sessions.length > 0;
  const connectedPeerIds = new Set(sessions.map((s) => s.peerEndpointId));
  const maxHostSessions = store.settings?.maxHostSessions || null;
  const hostFull = isHost && Boolean(maxHostSessions) && sessions.length >= maxHostSessions;
  const coopLabel = maxHostSessions ? `${sessions.length}/${maxHostSessions}` : `${sessions.length}`;
  const telemetry = store.telemetry || EMPTY_TELEMETRY;
  const onlineCount = store.friends.filter((f) => f.status === "online").length;
  const reconnectFriend =
    !isHost && !hasAnySession && store.lastPeer
      ? store.friends.find(
          (f) => f.endpointId === store.lastPeer.endpointId && f.status === "online"
        )
      : null;

  const st = store.settings?.streaming || {
    bitrateKbps: 20000,
    resolution: { width: 1920, height: 1080 },
    fps: 60,
  };

  const quickQualityCard =
    isHost && !session
      ? `
        <section class="card quick-quality-card">
          <div class="quick-quality-head">
            <span class="quick-quality-title">Quick Host Quality</span>
            <span class="quick-quality-summary mono" id="quick-quality-summary">${st.resolution?.height || 1080}p · ${st.fps || 60} FPS · ${Math.round((st.bitrateKbps || 20000) / 1000)} Mbps</span>
          </div>
          <div class="quick-quality-groups">
            <div class="pill-group" data-group="res" aria-label="Resolution preset">
              <div class="pill-thumb" aria-hidden="true"></div>
              ${RES_PRESETS.map(
                (r) =>
                  `<button type="button" class="pill-btn q-res-btn ${st.resolution?.height === r.height ? "active" : ""}" data-w="${r.width}" data-h="${r.height}">${r.label}</button>`
              ).join("")}
            </div>
            <div class="pill-group" data-group="fps" aria-label="FPS preset">
              <div class="pill-thumb" aria-hidden="true"></div>
              ${FPS_PRESETS.map(
                (fps) =>
                  `<button type="button" class="pill-btn q-fps-btn ${st.fps === fps ? "active" : ""}" data-fps="${fps}">${fps} FPS</button>`
              ).join("")}
            </div>
            <div class="pill-group" data-group="bps" aria-label="Bitrate preset">
              <div class="pill-thumb" aria-hidden="true"></div>
              ${BITRATE_PRESETS.map(
                (kbps) =>
                  `<button type="button" class="pill-btn q-bps-btn ${st.bitrateKbps === kbps ? "active" : ""}" data-bps="${kbps}">${Math.round(kbps / 1000)} Mbps</button>`
              ).join("")}
            </div>
          </div>
        </section>
      `
      : !isHost && !hasAnySession
        ? `
          <section class="card quick-quality-card">
            <div class="quick-quality-head">
              <span class="quick-quality-title">Client Mouse Mode</span>
              <span class="quick-quality-summary mono" id="quick-mouse-summary">${
                (store.settings?.clientMouseMode || "desktop") === "game"
                  ? "Relative mouse (FPS / 3D games)"
                  : "Visible cursor (Desktop & VMs)"
              }</span>
            </div>
            <div class="quick-quality-groups">
              <div class="pill-group" data-group="mouse" aria-label="Client mouse mode">
                <div class="pill-thumb" aria-hidden="true"></div>
                <button type="button" class="pill-btn q-mouse-btn ${(store.settings?.clientMouseMode || "desktop") === "desktop" ? "active" : ""}" data-mouse="desktop">Desktop Mode</button>
                <button type="button" class="pill-btn q-mouse-btn ${store.settings?.clientMouseMode === "game" ? "active" : ""}" data-mouse="game">Game Mode</button>
              </div>
            </div>
          </section>
        `
        : "";

  const dep = store.depStatus;
  const missingDeps = [];
  if (dep && !dep.sunshineInstalled) missingDeps.push("Sunshine");
  if (dep && !dep.moonlightInstalled) missingDeps.push("Moonlight");
  const isWinClient = /Win/i.test(navigator.platform || navigator.userAgent || "");
  if (dep && isWinClient && dep.gamepadSupported && !dep.gamepadInstalled) {
    missingDeps.push("ViGEmBus");
  }
  const depsBanner =
    missingDeps.length > 0
      ? `
        <section class="card conflict-banner" role="alert">
          <div class="conflict-banner-body">
            <div class="conflict-banner-title">Must install dependencies in Settings → Streaming Engines</div>
            <p class="conflict-banner-desc">
              Missing: <strong>${escapeHtml(missingDeps.join(", "))}</strong>. Photon needs these installed before hosting or connecting.
            </p>
          </div>
          <div class="conflict-banner-actions" style="display: flex; gap: 8px;">
            <button id="dash-open-engines-btn" class="btn btn-ghost btn-sm" type="button">Open Settings</button>
            <button id="dash-install-deps-btn" class="btn btn-primary btn-sm" type="button">Install Now</button>
          </div>
        </section>
      `
      : "";

  const pendingBanner = store.pendingSession
    ? `
      <section class="card conflict-banner" role="alert">
        <div class="conflict-banner-body">
          <div class="conflict-banner-title">Incoming Session Request</div>
          <p class="conflict-banner-desc">
            <strong>${escapeHtml(store.pendingSession.peerUsername)}</strong> wants to connect to this PC.
          </p>
        </div>
        <div class="conflict-banner-actions" style="display: flex; gap: 8px;">
          <button id="review-pending-session-btn" class="btn btn-primary btn-sm" type="button">
            Review &amp; Accept
          </button>
        </div>
      </section>
    `
    : "";

  const conflictBanner =
    !session && store.portConflict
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

  const isLinuxDep =
    dep?.platformId && dep.platformId !== "windows" && dep.platformId !== "macos";
  const isNativeLinuxSunshine =
    isLinuxDep &&
    Boolean(dep?.sunshineInstalled) &&
    !(dep?.sunshinePath || "").startsWith("flatpak:");
  const isVmGpu = (dep?.recommendedLinuxCaptureReason || "").includes("VM virtual GPU");
  const kmsBanner =
    isHost && !session && isNativeLinuxSunshine && !isVmGpu && !dep?.sunshineKmsReady
      ? `
        <section class="card conflict-banner" role="alert">
          <div class="conflict-banner-body">
            <div class="conflict-banner-title">KMS Capture Permission Needed for Smooth Hosting</div>
            <p class="conflict-banner-desc">
              Without <code>cap_sys_admin</code> on Sunshine, Hyprland/Wayland can freeze on a still image after 2 seconds.
            </p>
          </div>
          <div class="conflict-banner-actions" style="display: flex; gap: 8px;">
            <button id="dash-kms-recheck-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
            <button id="dash-grant-kms-btn" class="btn btn-primary btn-sm" type="button">Grant in Terminal</button>
          </div>
        </section>
      `
      : "";

  const isMacDep =
    dep?.platformId === "macos" || /Mac/i.test(navigator.platform || navigator.userAgent || "");
  const macBlackholeBanner =
    isMacDep && !dep?.blackholeInstalled
      ? `
        <section class="card conflict-banner" role="alert">
          <div class="conflict-banner-body">
            <div class="conflict-banner-title">Install BlackHole 2ch for Per-App Audio Muting on macOS</div>
            <p class="conflict-banner-desc">
              macOS needs <strong>BlackHole 2ch</strong> or a native Core Audio Process Tap helper to mute a specific app (like Discord) during streams.
            </p>
          </div>
          <div class="conflict-banner-actions" style="display: flex; gap: 8px;">
            <button id="dash-blackhole-recheck-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
            <button id="dash-install-blackhole-btn" class="btn btn-primary btn-sm" type="button">Install BlackHole 2ch</button>
          </div>
        </section>
      `
      : "";

  const macInputBanner =
    isHost && isMacDep && dep && !dep.macosInputReady
      ? `
        <section class="card conflict-banner" role="alert">
          <div class="conflict-banner-body">
            <div class="conflict-banner-title">Mouse &amp; Keyboard Permission Needed on macOS</div>
            <p class="conflict-banner-desc">
              Click <strong>Grant Access</strong> to open <em>Device Control and Data Access</em> (macOS 27.2.1) / <em>Accessibility</em>, toggle Photon ON, then quit (<code>Cmd+Q</code>) and reopen.
            </p>
          </div>
          <div class="conflict-banner-actions" style="display: flex; gap: 8px;">
            <button id="dash-mac-input-recheck-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
            <button id="dash-grant-mac-input-btn" class="btn btn-primary btn-sm" type="button">Grant Access</button>
          </div>
        </section>
      `
      : "";

  const anyLiveTunnel = sessions.some((s) => s.tunnelActive);
  const activeSessionBanner = hasAnySession
    ? `
      <div class="sessions-stack">
        ${
          sessions.length > 1
            ? `<div class="sessions-head">
                 <span class="badge badge-accent">Co-op Active · ${coopLabel} Friends</span>
                 <button id="disconnect-all-btn" class="btn btn-danger btn-sm" type="button">Disconnect All</button>
               </div>`
            : ""
        }
        ${sessions
          .map((s) => {
            const peerTel = store.telemetryByPeer?.[s.peerEndpointId] || telemetry;
            return `
              <section class="card session-banner" data-peer-id="${escapeHtml(s.peerEndpointId)}">
                <div class="session-banner-top">
                  <div class="session-banner-title">
                    <span class="status-dot ${s.tunnelActive ? "online" : "offline"}" aria-hidden="true"></span>
                    ${
                      isHost && s.playerSlot
                        ? `<span class="badge badge-accent mono" title="Co-op player slot (join order)">P${s.playerSlot}</span>`
                        : ""
                    }
                    Connected to <strong>${escapeHtml(s.peerUsername)}</strong>
                    <span class="badge ${s.tunnelActive ? "badge-online" : "badge-accent"}">
                      ${s.tunnelActive ? "QUIC Tunnel Live" : "Negotiating"}
                    </span>
                    <span class="badge js-session-path ${
                      peerTel.pathKind === "direct"
                        ? "badge-online"
                        : peerTel.pathKind === "relay"
                          ? "badge-warn"
                          : ""
                    }">${formatPathLabel(peerTel)}</span>
                    <span class="badge mono js-session-rtt">${
                      peerTel.connected && typeof peerTel.rttMs === "number"
                        ? `${peerTel.rttMs} ms`
                        : "— ms"
                    }</span>
                    <button class="badge latency-pill mono js-session-ping-btn ${latencyTier(peerTel.rttMs)}" type="button" data-peer-id="${escapeHtml(s.peerEndpointId)}" title="Run instant latency check to ${escapeHtml(s.peerUsername)}">Check Ping</button>
                    <span class="badge mono js-session-rate">${
                      peerTel.connected
                        ? `↓ ${peerTel.rxMbps.toFixed(1)} · ↑ ${peerTel.txMbps.toFixed(1)} Mbps`
                        : "↓ 0.0 · ↑ 0.0 Mbps"
                    }</span>
                  </div>
                  <button class="btn btn-danger btn-sm disconnect-peer-btn" type="button" data-peer-id="${escapeHtml(s.peerEndpointId)}">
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
                  <span class="flow-node">${escapeHtml(s.peerUsername)}</span>
                </div>

                <div class="session-banner-top" style="flex-wrap: wrap; gap: 10px;">
                  <div class="card-desc mono" style="margin: 0; font-size: 11px;">
                    TCP ${escapeHtml((s.tcpPorts || []).join(", "))}
                    · UDP ${escapeHtml((s.udpPorts || []).join(", "))}
                  </div>
                  <div class="perm-pills">
                    ${
                      isHost
                        ? `<button type="button" class="badge live-perm-btn ${s.permissions?.gamepad ? "badge-online" : ""}" data-perm="gamepad" title="Toggle Gamepad mid-session (reloads Sunshine ~2–3s)">
                             Gamepad ${s.permissions?.gamepad ? "ON" : "OFF"}
                           </button>
                           <button type="button" class="badge live-perm-btn ${s.permissions?.mouse ? "badge-online" : ""}" data-perm="mouse" title="Toggle Mouse mid-session (reloads Sunshine ~2–3s)">
                             Mouse ${s.permissions?.mouse ? "ON" : "OFF"}
                           </button>
                           <button type="button" class="badge live-perm-btn ${s.permissions?.keyboard ? "badge-online" : ""}" data-perm="keyboard" title="Toggle Keyboard mid-session (reloads Sunshine ~2–3s)">
                             Keyboard ${s.permissions?.keyboard ? "ON" : "OFF"}
                           </button>`
                        : `<span class="badge ${s.permissions?.gamepad ? "badge-online" : ""}">
                             Gamepad ${s.permissions?.gamepad ? "ON" : "OFF"}
                           </span>
                           <span class="badge ${s.permissions?.mouse ? "badge-online" : ""}">
                             Mouse ${s.permissions?.mouse ? "ON" : "OFF"}
                           </span>
                           <span class="badge ${s.permissions?.keyboard ? "badge-online" : ""}">
                             Keyboard ${s.permissions?.keyboard ? "ON" : "OFF"}
                           </span>`
                    }
                  </div>
                </div>
              </section>
            `;
          })
          .join("")}

        ${
          anyLiveTunnel
            ? `
              <section class="card" style="padding: 12px 16px;">
                <div class="chat-panel" style="margin-top: 0; padding-top: 0; border-top: none;">
                  <div class="chat-log" id="chat-log">
                    ${
                      store.chatMessages.length === 0
                        ? `<div class="chat-empty">Encrypted quick chat${sessions.length > 1 ? " (broadcasts to all connected friends)" : ""} — share game codes or links directly over QUIC.</div>`
                        : store.chatMessages.map(chatMessageMarkup).join("")
                    }
                  </div>
                  <form id="chat-form" class="chat-form">
                    <input id="chat-input" class="input" type="text" maxlength="512" placeholder="Send a message or room code…" autocomplete="off" />
                    <button id="chat-paste-btn" class="btn btn-secondary btn-sm" type="button" title="Paste clipboard and send">Paste</button>
                    <button class="btn btn-primary btn-sm" type="submit">Send</button>
                  </form>
                </div>
              </section>
            `
            : ""
        }
      </div>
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
              const isConnected = connectedPeerIds.has(friend.endpointId);
              const canRequest = !isHost && online && !hasAnySession;
              const label = isConnected
                ? "Connected"
                : !isHost && hasAnySession
                  ? "Session active"
                  : isHost
                    ? online
                      ? hostFull
                        ? `Host Full (${maxHostSessions}/${maxHostSessions})`
                        : friend.autoAccept
                          ? "Auto-Accept Ready"
                          : "Waiting for request"
                      : "Offline"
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
                    <div class="friend-status-right">
                      ${
                        online
                          ? `<button
                               type="button"
                               class="latency-pill mono ${latencyTier(friend.latencyMs)}"
                               data-ping-id="${escapeHtml(friend.endpointId)}"
                               title="Click to check live latency to ${escapeHtml(friend.username)}"
                             >${typeof friend.latencyMs === "number" ? `${friend.latencyMs} ms` : "Ping"}</button>`
                          : `<span class="status-label offline">Offline</span>`
                      }
                    </div>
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
      <div style="display: flex; align-items: center; gap: 8px;">
        ${
          reconnectFriend
            ? `<button id="reconnect-btn" class="btn btn-primary btn-sm" type="button" data-endpoint-id="${escapeHtml(reconnectFriend.endpointId)}">Reconnect to ${escapeHtml(reconnectFriend.username)}</button>`
            : ""
        }
        <button id="refresh-presence-btn" class="btn btn-secondary btn-sm" type="button" ${store.networkReady ? "" : "disabled"}>
          ${REFRESH_ICON}
          <span>Refresh Presence</span>
        </button>
      </div>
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
            <span id="hero-path-badge" class="micro-badge ${
              telemetry.connected && telemetry.pathKind === "direct"
                ? "is-direct"
                : telemetry.connected && telemetry.pathKind === "relay"
                  ? "is-relay"
                  : ""
            }">${formatPathLabel(telemetry)}</span>
            <span class="micro-badge">Whitelist Only</span>
            ${isHost && sessions.length > 0 ? `<span class="micro-badge is-direct">Co-op: ${coopLabel}</span>` : ""}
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

    ${depsBanner}
    ${quickQualityCard}
    ${pendingBanner}
    ${conflictBanner}
    ${kmsBanner}
    ${macInputBanner}
    ${macBlackholeBanner}
    ${inputCheckMarkup({ mode: store.mode, session, sessions, maxHostSessions })}
    ${activeSessionBanner}
    ${friendsMarkup}
  `;

  mountInputCheck(root, {
    mode: store.mode,
    session,
    sessions,
    remoteInput: store.remoteInput,
    remoteInputs: store.remoteInputs,
  });

  // Snap sliding thumbs to the active quality buttons without animating on initial render.
  root.querySelectorAll(".quick-quality-card .pill-group").forEach((group) => {
    positionPillThumb(group, true);
  });

  const updateQualitySummary = () => {
    const s = store.settings?.streaming;
    const summaryEl = root.querySelector("#quick-quality-summary");
    if (summaryEl && s) {
      summaryEl.textContent = `${s.resolution?.height || 1080}p · ${s.fps || 60} FPS · ${Math.round((s.bitrateKbps || 20000) / 1000)} Mbps`;
    }
  };

  const saveQuickStreaming = async (patch, clickedBtn) => {
    const group = clickedBtn?.closest(".pill-group");
    const prevActive = group?.querySelector(".pill-btn.active");
    if (group && clickedBtn && prevActive !== clickedBtn) {
      prevActive?.classList.remove("active");
      clickedBtn.classList.add("active");
      positionPillThumb(group, false);
    }

    const prevSettings = store.settings;
    const next = {
      ...store.settings,
      streaming: {
        ...store.settings.streaming,
        ...patch,
      },
    };
    store.settings = next;
    updateQualitySummary();

    try {
      store.settings = await api.updateSettings(next);
      updateQualitySummary();
    } catch (err) {
      // Revert visual toggle smoothly if save failed.
      store.settings = prevSettings;
      if (group && prevActive && prevActive !== clickedBtn) {
        clickedBtn.classList.remove("active");
        prevActive.classList.add("active");
        positionPillThumb(group, false);
      }
      updateQualitySummary();
      showToast(String(err), "error");
    }
  };

  root.querySelectorAll(".q-res-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const width = Number(btn.getAttribute("data-w"));
      const height = Number(btn.getAttribute("data-h"));
      saveQuickStreaming({ resolution: { width, height } }, btn);
    });
  });

  root.querySelectorAll(".q-fps-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      saveQuickStreaming({ fps: Number(btn.getAttribute("data-fps")) }, btn);
    });
  });

  root.querySelectorAll(".q-bps-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      saveQuickStreaming({ bitrateKbps: Number(btn.getAttribute("data-bps")) }, btn);
    });
  });

  root.querySelectorAll(".q-mouse-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const nextMode = btn.getAttribute("data-mouse") || "desktop";
      const group = btn.closest(".pill-group");
      const prevActive = group?.querySelector(".pill-btn.active");
      if (group && prevActive !== btn) {
        prevActive?.classList.remove("active");
        btn.classList.add("active");
        positionPillThumb(group, false);
      }
      const summary = root.querySelector("#quick-mouse-summary");
      if (summary) {
        summary.textContent =
          nextMode === "game" ? "Relative mouse (FPS / 3D games)" : "Visible cursor (Desktop & VMs)";
      }
      const prevSettings = store.settings;
      const next = { ...store.settings, clientMouseMode: nextMode };
      store.settings = next;
      try {
        store.settings = await api.updateSettings(next);
      } catch (err) {
        store.settings = prevSettings;
        if (group && prevActive && prevActive !== btn) {
          btn.classList.remove("active");
          prevActive.classList.add("active");
          positionPillThumb(group, false);
        }
        showToast(String(err), "error");
      }
    });
  });

  root.querySelectorAll("[data-ping-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const endpointId = btn.getAttribute("data-ping-id");
      if (!endpointId) return;
      btn.disabled = true;
      const prevText = btn.textContent;
      btn.textContent = "…";
      try {
        const ms = await api.pingFriend(endpointId);
        if (typeof ms === "number") {
          btn.textContent = `${ms} ms`;
          btn.className = `latency-pill mono ${latencyTier(ms)}`;
          const friend = store.friends.find((f) => f.endpointId === endpointId);
          if (friend) friend.latencyMs = ms;
        } else {
          btn.textContent = prevText;
          showToast("Peer did not respond to latency check.", "error");
        }
      } catch (err) {
        btn.textContent = prevText;
        showToast(String(err), "error");
      } finally {
        btn.disabled = false;
      }
    });
  });

  root.querySelectorAll(".js-session-ping-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const peerId = btn.getAttribute("data-peer-id");
      if (!peerId) return;
      btn.disabled = true;
      btn.textContent = "Pinging…";
      try {
        const ms = await api.pingFriend(peerId);
        if (typeof ms === "number") {
          btn.textContent = `${ms} ms`;
          btn.className = `badge latency-pill mono js-session-ping-btn ${latencyTier(ms)}`;
          const friend = store.friends.find((f) => f.endpointId === peerId);
          showToast(`Ping to ${friend?.username || "peer"}: ${ms} ms`, "success");
        } else {
          btn.textContent = "Timeout";
          showToast("Latency check timed out.", "error");
        }
      } catch (err) {
        btn.textContent = "Check Ping";
        showToast(String(err), "error");
      } finally {
        btn.disabled = false;
      }
    });
  });

  root.querySelectorAll(".chat-copy-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.getAttribute("data-text") || "";
      try {
        await navigator.clipboard.writeText(text);
        showToast("Copied message to clipboard.", "success");
      } catch {
        window.prompt("Copy message:", text);
      }
    });
  });

  const sendChatText = async (text) => {
    const trimmed = String(text || "").trim();
    if (!trimmed) return;
    try {
      const payload = await api.sendChatMessage(trimmed);
      store.chatMessages.push(payload);
      if (store.chatMessages.length > 50) store.chatMessages.shift();
      appendChatMessage(payload);
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  root.querySelector("#chat-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const input = root.querySelector("#chat-input");
    if (!input) return;
    const text = input.value;
    input.value = "";
    await sendChatText(text);
  });

  root.querySelector("#dash-grant-mac-input-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.requestMacosInputPermission();
      rerender();
      if (store.depStatus?.macosInputReady) {
        showToast("Mouse & Keyboard permission is already granted!", "success");
      } else {
        showToast("Opened System Settings — toggle Photon ON, then quit (Cmd+Q) and reopen Photon.", "success");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  root.querySelector("#dash-mac-input-recheck-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.getDependencyStatus();
      rerender();
      if (store.depStatus?.macosInputReady) {
        showToast("Mouse & Keyboard permission is ready!", "success");
      } else {
        showToast("Not granted yet. Toggle Photon ON, then quit (Cmd+Q) and reopen Photon.");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  root.querySelector("#dash-install-blackhole-btn")?.addEventListener("click", async (e) => {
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

  root.querySelector("#dash-blackhole-recheck-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.getDependencyStatus();
      rerender();
      if (store.depStatus?.blackholeInstalled) {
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

  root.querySelector("#chat-paste-btn")?.addEventListener("click", async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) {
        showToast("Clipboard is empty.");
        return;
      }
      await sendChatText(text);
    } catch {
      showToast("Clipboard read unavailable — paste into the box instead.", "error");
    }
  });

  root.querySelector("#go-friends-btn")?.addEventListener("click", () => {
    navigate("friends");
  });

  root.querySelector("#empty-copy-btn")?.addEventListener("click", () => {
    copyFriendCode();
  });

  root.querySelector("#dash-grant-kms-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    btn.textContent = "Opening…";
    try {
      const status = await api.grantSunshineKms();
      store.depStatus = status;
      if (status.sunshineKmsReady) {
        showToast("KMS capture permission is already enabled!", "success");
        rerender();
      } else {
        showToast("Terminal opened. Enter your sudo password, then click Re-check.", "success");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
      btn.textContent = "Grant in Terminal";
    }
  });

  root.querySelector("#dash-kms-recheck-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      const status = await api.getDependencyStatus();
      store.depStatus = status;
      if (status.sunshineKmsReady) {
        showToast("KMS capture permission verified! Ready for smooth hosting.", "success");
      } else {
        showToast("CAP_SYS_ADMIN not detected yet. Finish the terminal prompt and try again.");
      }
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      btn.disabled = false;
    }
  });

  root.querySelector("#dash-open-engines-btn")?.addEventListener("click", () => {
    navigate("settings");
    setTimeout(() => {
      document.getElementById("streaming-engines-section")?.scrollIntoView({ behavior: "smooth", block: "center" });
    }, 60);
  });

  root.querySelector("#dash-install-deps-btn")?.addEventListener("click", async () => {
    try {
      const status = store.depStatus || (await api.getDependencyStatus());
      store.depStatus = status;
      openSetupModal(status, (updated) => {
        store.depStatus = updated;
        rerender();
      });
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelector("#review-pending-session-btn")?.addEventListener("click", () => {
    if (store.pendingSession) {
      openSessionModal(store.pendingSession, () => rerender());
    }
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

  root.querySelectorAll(".live-perm-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const key = btn.getAttribute("data-perm");
      const current = sessions[0]?.permissions || { gamepad: true, mouse: true, keyboard: true };
      if (!key) return;
      const nextPerms = {
        gamepad: Boolean(current.gamepad),
        mouse: Boolean(current.mouse),
        keyboard: Boolean(current.keyboard),
        [key]: !current[key],
      };
      root.querySelectorAll(".live-perm-btn").forEach((b) => {
        b.disabled = true;
      });
      showToast("Applying permission change — reloading Sunshine (~2–3s)…");
      try {
        const snap = await api.updateLivePermissions(nextPerms);
        store.activeSessions = snap;
        store.activeSession = snap[0] || null;
        showToast("Permissions updated!", "success");
        rerender();
      } catch (err) {
        showToast(String(err), "error");
        root.querySelectorAll(".live-perm-btn").forEach((b) => {
          b.disabled = false;
        });
      }
    });
  });

  root.querySelectorAll(".disconnect-peer-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const peerId = btn.getAttribute("data-peer-id");
      btn.disabled = true;
      try {
        await api.stopSession(peerId);
        showToast("Friend disconnected.");
      } catch (err) {
        showToast(String(err), "error");
        btn.disabled = false;
      }
    });
  });

  root.querySelector("#disconnect-all-btn")?.addEventListener("click", async (e) => {
    e.currentTarget.disabled = true;
    try {
      await api.stopSession(null);
      store.activeSession = null;
      store.activeSessions = [];
      store.remoteInput = { mouse: false, keyboard: false, gamepad: false, gamepadConnected: false };
      store.remoteInputs = {};
      store.telemetry = { ...EMPTY_TELEMETRY };
      store.telemetryByPeer = {};
      store.chatMessages = [];
      showToast("All sessions disconnected.");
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

  const triggerSessionRequest = async (endpointId, btn, restoreLabel) => {
    if (!endpointId) return;
    if (store.depStatus && !store.depStatus.moonlightInstalled) {
      showToast("Must install Moonlight in Settings → Streaming Engines before connecting.", "error");
      openSetupModal(store.depStatus, (updated) => {
        store.depStatus = updated;
        rerender();
      });
      return;
    }
    if (btn) {
      btn.disabled = true;
      btn.textContent = "Waiting…";
    }
    try {
      const outcome = await api.sendSessionRequest(endpointId);
      if (outcome.accepted && outcome.session) {
        store.activeSession = outcome.session;
        saveLastPeer(endpointId, outcome.session.peerUsername);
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
      if (btn && restoreLabel) btn.textContent = restoreLabel;
      rerender();
    }
  };

  root.querySelector("#reconnect-btn")?.addEventListener("click", (e) => {
    const btn = e.currentTarget;
    triggerSessionRequest(btn.getAttribute("data-endpoint-id"), btn, "Reconnect");
  });

  root.querySelectorAll(".session-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      triggerSessionRequest(btn.getAttribute("data-endpoint-id"), btn, "Request Session");
    });
  });
}

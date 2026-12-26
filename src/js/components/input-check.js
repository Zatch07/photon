// Live in-app Mouse, Keyboard, and Controller tester.
// - When idle or in Client mode: detects local input via Pointer, Keyboard, and Gamepad APIs
//   (and forwards boolean-only activity to the Host while streaming).
// - When hosting an active session: switches automatically to show the connected Client's live
//   input activity received over the encrypted QUIC tunnel.

import { api } from "../api.js";
import { escapeHtml } from "../state.js";

const MOUSE_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="6" y="3" width="12" height="18" rx="6"/><line x1="12" y1="7" x2="12" y2="11"/></svg>`;

const KEYBOARD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="5" width="20" height="14" rx="2"/><line x1="6" y1="9" x2="6" y2="9"/><line x1="10" y1="9" x2="10" y2="9"/><line x1="14" y1="9" x2="14" y2="9"/><line x1="18" y1="9" x2="18" y2="9"/><line x1="7" y1="15" x2="17" y2="15"/></svg>`;

const GAMEPAD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="6" y1="11" x2="10" y2="11"/><line x1="8" y1="9" x2="8" y2="13"/><line x1="15" y1="12" x2="15.01" y2="12"/><line x1="18" y1="10" x2="18.01" y2="10"/><rect x="2" y="6" width="20" height="12" rx="6"/></svg>`;

const GLOW_HOLD_MS = 450;
const REMOTE_GLOW_HOLD_MS = 600;
const REPORT_KEEPALIVE_MS = 350;
const AXIS_DEADZONE = 0.2;
const BUTTON_THRESHOLD = 0.2;

let cleanupActive = null;
let remoteHandler = null;

/**
 * Returns the HTML markup for the compact Input Check strip rendered on the Dashboard.
 */
export function inputCheckMarkup({ mode = "client", session = null, sessions = [], maxHostSessions = null } = {}) {
  const activeList = mode === "host" ? (sessions?.length ? sessions : session ? [session] : []) : [];
  const showingMulti = mode === "host" && activeList.length > 1;
  const showingRemote = mode === "host" && activeList.length >= 1;

  if (showingMulti) {
    const anyLive = activeList.some((s) => s.tunnelActive);
    const capLabel = maxHostSessions ? `${activeList.length}/${maxHostSessions}` : `${activeList.length}`;
    return `
      <section class="card input-check-card is-remote" id="input-check-card">
        <div class="input-check-header">
          <div>
            <h3 class="input-check-title">Input Check</h3>
            <p class="input-check-sub">Live per-player input activity from ${activeList.length} connected friends over QUIC.</p>
          </div>
          <span class="badge ${anyLive ? "badge-accent" : ""} input-source-badge" id="input-source-badge">Co-op: ${capLabel}</span>
        </div>
        <div class="multi-input-list">
          ${activeList
            .map((s) => {
              const pid = escapeHtml(s.peerEndpointId);
              const name = escapeHtml(s.peerUsername || "Friend");
              const mOff = s.permissions?.mouse === false;
              const kOff = s.permissions?.keyboard === false;
              const gOff = s.permissions?.gamepad === false;
              return `
                <div class="multi-input-row" data-peer-id="${pid}">
                  <span class="multi-input-name">${s.playerSlot ? `<span class="badge badge-accent mono" style="margin-right: 6px;">P${s.playerSlot}</span>` : ""}${name}</span>
                  <div class="multi-input-pills">
                    <span class="input-mini-pill ${mOff ? "is-perm-off" : ""}" data-kind="mouse">${MOUSE_ICON}<span>Mouse</span></span>
                    <span class="input-mini-pill ${kOff ? "is-perm-off" : ""}" data-kind="keyboard">${KEYBOARD_ICON}<span>Keys</span></span>
                    <span class="input-mini-pill ${gOff ? "is-perm-off" : ""}" data-kind="gamepad">${GAMEPAD_ICON}<span>Pad</span></span>
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>
      </section>
    `;
  }

  const single = showingRemote ? activeList[0] : session;
  const peer = showingRemote ? escapeHtml(single.peerUsername || "Client") : "";
  const singleSlot = showingRemote && single.playerSlot ? `P${single.playerSlot} · ` : "";
  const badgeText = showingRemote
    ? single.tunnelActive
      ? `${singleSlot}${peer}`
      : `Waiting: ${singleSlot}${peer}`
    : session && mode === "client" && session.tunnelActive
      ? "Local → Host"
      : "Local";
  const badgeClass = showingRemote && single.tunnelActive ? "badge badge-accent" : "badge";
  const subtitle = showingRemote
    ? single.tunnelActive
      ? `Live input activity from ${peer} over QUIC (booleans only — no keys logged).`
      : `Waiting for ${peer}'s QUIC tunnel before showing live client input.`
    : "Move your mouse, press a key, or use a controller — icons glow on live input.";

  const mouseIdle = showingRemote && single.permissions?.mouse === false ? "Blocked" : "Idle";
  const keyIdle = showingRemote && single.permissions?.keyboard === false ? "Blocked" : "Idle";
  const padIdle =
    showingRemote && single.permissions?.gamepad === false ? "Blocked" : "None detected";

  return `
    <section class="card input-check-card ${showingRemote ? "is-remote" : ""}" id="input-check-card">
      <div class="input-check-header">
        <div>
          <h3 class="input-check-title">Input Check</h3>
          <p class="input-check-sub">${subtitle}</p>
        </div>
        <span class="${badgeClass} input-source-badge" id="input-source-badge">${badgeText}</span>
      </div>
      <div class="input-check-grid">
        <div class="input-tile ${mouseIdle === "Blocked" ? "is-perm-off" : ""}" id="input-tile-mouse">
          <div class="input-tile-icon">${MOUSE_ICON}</div>
          <div class="input-tile-meta">
            <span class="input-tile-name">Mouse</span>
            <span class="input-tile-state mono" id="input-state-mouse">${mouseIdle}</span>
          </div>
        </div>

        <div class="input-tile ${keyIdle === "Blocked" ? "is-perm-off" : ""}" id="input-tile-keyboard">
          <div class="input-tile-icon">${KEYBOARD_ICON}</div>
          <div class="input-tile-meta">
            <span class="input-tile-name">Keyboard</span>
            <span class="input-tile-state mono" id="input-state-keyboard">${keyIdle}</span>
          </div>
        </div>

        <div class="input-tile ${padIdle === "Blocked" ? "is-perm-off" : ""}" id="input-tile-gamepad">
          <div class="input-tile-icon">${GAMEPAD_ICON}</div>
          <div class="input-tile-meta">
            <span class="input-tile-name">Controller</span>
            <span class="input-tile-state mono" id="input-state-gamepad">${padIdle}</span>
          </div>
        </div>
      </div>
    </section>
  `;
}

/**
 * Updates the mounted Host Input Check tiles directly when a `photon://remote-input`
 * event arrives (avoids re-rendering the entire Dashboard).
 */
export function applyRemoteInput(payload) {
  if (typeof remoteHandler === "function") {
    remoteHandler(payload || { mouse: false, keyboard: false, gamepad: false, gamepadConnected: false });
  }
}

/**
 * Detaches any previous Input Check listeners, timers, and animation loop.
 */
export function unmountInputCheck() {
  remoteHandler = null;
  if (typeof cleanupActive === "function") {
    cleanupActive();
    cleanupActive = null;
  }
}

/**
 * Attaches either Remote Client telemetry (when hosting 1–4 friends) or
 * local Mouse, Keyboard, and HTML5 Gamepad listeners to the Dashboard strip.
 */
export function mountInputCheck(
  root,
  { mode = "client", session = null, sessions = [], remoteInput = null, remoteInputs = {} } = {}
) {
  unmountInputCheck();

  const activeList = mode === "host" ? (sessions?.length ? sessions : session ? [session] : []) : [];
  if (mode === "host" && activeList.length > 1) {
    mountMultiRemoteHostView(root, activeList, remoteInputs);
    return;
  }

  const mouseTile = root.querySelector("#input-tile-mouse");
  const mouseState = root.querySelector("#input-state-mouse");
  const keyTile = root.querySelector("#input-tile-keyboard");
  const keyState = root.querySelector("#input-state-keyboard");
  const padTile = root.querySelector("#input-tile-gamepad");
  const padState = root.querySelector("#input-state-gamepad");

  if (!mouseTile || !keyTile || !padTile) return;

  if (mode === "host" && activeList.length === 1) {
    const single = activeList[0];
    mountRemoteHostView({
      mouseTile,
      mouseState,
      keyTile,
      keyState,
      padTile,
      padState,
      permissions: single.permissions || { mouse: true, keyboard: true, gamepad: true },
      initial: remoteInputs[single.peerEndpointId] || remoteInput,
    });
    return;
  }

  mountLocalView({
    mouseTile,
    mouseState,
    keyTile,
    keyState,
    padTile,
    padState,
    forwardToHost: mode === "client" && Boolean(session?.tunnelActive),
  });
}

function mountMultiRemoteHostView(root, sessions, remoteInputs) {
  const timers = new Map();
  const permsByPeer = new Map(
    sessions.map((s) => [s.peerEndpointId, s.permissions || { mouse: true, keyboard: true, gamepad: true }])
  );

  const applyPeer = (peerId, data) => {
    const row = Array.from(root.querySelectorAll(".multi-input-row")).find(
      (el) => el.getAttribute("data-peer-id") === peerId
    );
    if (!row) return;
    const perms = permsByPeer.get(peerId) || { mouse: true, keyboard: true, gamepad: true };

    for (const kind of ["mouse", "keyboard", "gamepad"]) {
      const pill = row.querySelector(`.input-mini-pill[data-kind="${kind}"]`);
      if (!pill) continue;
      const timerKey = `${peerId}:${kind}`;
      if (timers.has(timerKey)) {
        window.clearTimeout(timers.get(timerKey));
        timers.delete(timerKey);
      }
      const allowed = perms[kind] !== false;
      const active = Boolean(data?.[kind]);
      pill.classList.toggle("is-perm-off", !allowed);
      if (kind === "gamepad") {
        pill.classList.toggle("is-connected", Boolean(data?.gamepadConnected));
      }
      if (active) {
        pill.classList.toggle("is-active", allowed);
        pill.classList.toggle("is-blocked", !allowed);
        timers.set(
          timerKey,
          window.setTimeout(() => {
            pill.classList.remove("is-active", "is-blocked");
            timers.delete(timerKey);
          }, REMOTE_GLOW_HOLD_MS)
        );
      } else {
        pill.classList.remove("is-active", "is-blocked");
      }
    }
  };

  remoteHandler = (payload) => {
    const pid = payload?.peerEndpointId;
    if (pid) applyPeer(pid, payload);
  };

  for (const s of sessions) {
    if (remoteInputs[s.peerEndpointId]) {
      applyPeer(s.peerEndpointId, remoteInputs[s.peerEndpointId]);
    }
  }

  cleanupActive = () => {
    for (const id of timers.values()) window.clearTimeout(id);
    timers.clear();
  };
}

function mountRemoteHostView({
  mouseTile,
  mouseState,
  keyTile,
  keyState,
  padTile,
  padState,
  permissions,
  initial,
}) {
  const timers = { mouse: 0, key: 0, pad: 0 };
  let lastGamepadConnected = Boolean(initial?.gamepadConnected);

  const setRemoteTile = (tile, labelEl, active, allowed, bucket, idleLabel) => {
    if (timers[bucket]) {
      window.clearTimeout(timers[bucket]);
      timers[bucket] = 0;
    }

    tile.classList.toggle("is-perm-off", !allowed);
    if (active) {
      tile.classList.toggle("is-active", allowed);
      tile.classList.toggle("is-blocked", !allowed);
      if (labelEl) labelEl.textContent = allowed ? "Active" : "Blocked";
      timers[bucket] = window.setTimeout(() => {
        tile.classList.remove("is-active", "is-blocked");
        if (labelEl) labelEl.textContent = allowed ? idleLabel() : "Blocked";
      }, REMOTE_GLOW_HOLD_MS);
    } else {
      tile.classList.remove("is-active", "is-blocked");
      if (labelEl) labelEl.textContent = allowed ? idleLabel() : "Blocked";
    }
  };

  const apply = (payload) => {
    const data = payload || {};
    lastGamepadConnected = Boolean(data.gamepadConnected);
    padTile.classList.toggle("is-connected", lastGamepadConnected);

    setRemoteTile(mouseTile, mouseState, Boolean(data.mouse), permissions.mouse !== false, "mouse", () => "Idle");
    setRemoteTile(keyTile, keyState, Boolean(data.keyboard), permissions.keyboard !== false, "key", () => "Idle");
    setRemoteTile(
      padTile,
      padState,
      Boolean(data.gamepad),
      permissions.gamepad !== false,
      "pad",
      () => (lastGamepadConnected ? "Connected" : "None detected")
    );
  };

  remoteHandler = apply;
  if (initial) {
    apply(initial);
  }

  cleanupActive = () => {
    window.clearTimeout(timers.mouse);
    window.clearTimeout(timers.key);
    window.clearTimeout(timers.pad);
  };
}

function mountLocalView({
  mouseTile,
  mouseState,
  keyTile,
  keyState,
  padTile,
  padState,
  forwardToHost,
}) {
  const timers = { mouse: 0, key: 0, pad: 0 };
  const activeFlags = { mouse: false, keyboard: false, gamepad: false, gamepadConnected: false };
  let lastReportedKey = "";
  let lastReportedAt = 0;

  const maybeReport = (force = false) => {
    if (!forwardToHost) return;
    const key = `${+activeFlags.mouse}${+activeFlags.keyboard}${+activeFlags.gamepad}${+activeFlags.gamepadConnected}`;
    const now = performance.now();
    const anyActive = activeFlags.mouse || activeFlags.keyboard || activeFlags.gamepad;
    const dueKeepalive = anyActive && now - lastReportedAt >= REPORT_KEEPALIVE_MS;
    if (!force && key === lastReportedKey && !dueKeepalive) return;
    lastReportedKey = key;
    lastReportedAt = now;
    api.reportClientInput({ ...activeFlags }).catch(() => {});
  };

  const flash = (tile, labelEl, text, bucket) => {
    const flagKey = bucket === "key" ? "keyboard" : bucket === "pad" ? "gamepad" : "mouse";
    activeFlags[flagKey] = true;
    tile.classList.add("is-active");
    if (labelEl) labelEl.textContent = text;
    maybeReport(false);

    if (timers[bucket]) window.clearTimeout(timers[bucket]);
    timers[bucket] = window.setTimeout(() => {
      activeFlags[flagKey] = false;
      tile.classList.remove("is-active");
      if (bucket === "pad") {
        const connected = safeGamepads().filter(Boolean);
        activeFlags.gamepadConnected = connected.length > 0;
        if (labelEl) {
          labelEl.textContent =
            connected.length > 0 ? shortPadName(connected[0].id, connected.length) : "None detected";
        }
      } else if (labelEl) {
        labelEl.textContent = "Idle";
      }
      maybeReport(true);
    }, GLOW_HOLD_MS);
  };

  let lastMoveFlash = 0;
  const onPointerMove = () => {
    const now = performance.now();
    if (now - lastMoveFlash < 80) return;
    lastMoveFlash = now;
    flash(mouseTile, mouseState, "Moving", "mouse");
  };

  const onPointerDown = (e) => {
    const btn =
      e.button === 0 ? "Left Click" : e.button === 1 ? "Middle Click" : e.button === 2 ? "Right Click" : `Button ${e.button}`;
    flash(mouseTile, mouseState, btn, "mouse");
  };

  const onWheel = () => {
    flash(mouseTile, mouseState, "Scroll", "mouse");
  };

  const onKeyDown = (e) => {
    const label = e.key === " " ? "Space" : e.key.length > 10 ? e.key.slice(0, 10) : e.key;
    flash(keyTile, keyState, `Key: ${label}`, "key");
  };

  const refreshPadIdleState = () => {
    const connected = safeGamepads().filter(Boolean);
    activeFlags.gamepadConnected = connected.length > 0;
    padTile.classList.toggle("is-connected", connected.length > 0);
    if (!padTile.classList.contains("is-active") && padState) {
      padState.textContent =
        connected.length > 0 ? shortPadName(connected[0].id, connected.length) : "None detected";
    }
    maybeReport(false);
  };

  let rafId = 0;
  const pollGamepads = () => {
    const connected = safeGamepads().filter(Boolean);
    activeFlags.gamepadConnected = connected.length > 0;
    padTile.classList.toggle("is-connected", connected.length > 0);

    let activeText = null;
    for (const pad of connected) {
      const btnIdx = pad.buttons.findIndex((b) => b && (b.pressed || b.value > BUTTON_THRESHOLD));
      if (btnIdx >= 0) {
        activeText = `Btn ${btnIdx}`;
        break;
      }
      const axisIdx = pad.axes.findIndex((v) => Math.abs(v) > AXIS_DEADZONE);
      if (axisIdx >= 0) {
        activeText = axisIdx < 2 ? "Left Stick" : "Right Stick";
        break;
      }
    }

    if (activeText) {
      flash(padTile, padState, activeText, "pad");
    } else if (!padTile.classList.contains("is-active") && padState) {
      padState.textContent =
        connected.length > 0 ? shortPadName(connected[0].id, connected.length) : "None detected";
    }

    rafId = window.requestAnimationFrame(pollGamepads);
  };

  window.addEventListener("pointermove", onPointerMove, { passive: true });
  window.addEventListener("pointerdown", onPointerDown, { passive: true });
  window.addEventListener("wheel", onWheel, { passive: true });
  window.addEventListener("keydown", onKeyDown, { passive: true });
  window.addEventListener("gamepadconnected", refreshPadIdleState);
  window.addEventListener("gamepaddisconnected", refreshPadIdleState);

  refreshPadIdleState();
  rafId = window.requestAnimationFrame(pollGamepads);

  cleanupActive = () => {
    window.cancelAnimationFrame(rafId);
    window.clearTimeout(timers.mouse);
    window.clearTimeout(timers.key);
    window.clearTimeout(timers.pad);
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerdown", onPointerDown);
    window.removeEventListener("wheel", onWheel);
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("gamepadconnected", refreshPadIdleState);
    window.removeEventListener("gamepaddisconnected", refreshPadIdleState);
  };
}

function safeGamepads() {
  try {
    return typeof navigator.getGamepads === "function" ? Array.from(navigator.getGamepads()) : [];
  } catch {
    return [];
  }
}

function shortPadName(rawId, count) {
  const lower = String(rawId || "").toLowerCase();
  let name = "Connected";
  if (lower.includes("xbox") || lower.includes("xinput")) name = "Xbox Pad";
  else if (lower.includes("dualsense")) name = "DualSense";
  else if (lower.includes("dualshock") || lower.includes("sony")) name = "DualShock";
  else if (lower.includes("pro controller") || lower.includes("nintendo")) name = "Switch Pro";
  else if (lower.includes("8bitdo")) name = "8BitDo";
  return count > 1 ? `${name} (${count})` : name;
}

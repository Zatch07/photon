// Live in-app Mouse, Keyboard, and Controller tester.
// Zero extra dependencies — uses Pointer Events, Keyboard Events, and the HTML5 Gamepad API.

const MOUSE_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="6" y="3" width="12" height="18" rx="6"/><line x1="12" y1="7" x2="12" y2="11"/></svg>`;

const KEYBOARD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="5" width="20" height="14" rx="2"/><line x1="6" y1="9" x2="6" y2="9"/><line x1="10" y1="9" x2="10" y2="9"/><line x1="14" y1="9" x2="14" y2="9"/><line x1="18" y1="9" x2="18" y2="9"/><line x1="7" y1="15" x2="17" y2="15"/></svg>`;

const GAMEPAD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="6" y1="11" x2="10" y2="11"/><line x1="8" y1="9" x2="8" y2="13"/><line x1="15" y1="12" x2="15.01" y2="12"/><line x1="18" y1="10" x2="18.01" y2="10"/><rect x="2" y="6" width="20" height="12" rx="6"/></svg>`;

const GLOW_HOLD_MS = 450;
const AXIS_DEADZONE = 0.2;
const BUTTON_THRESHOLD = 0.2;

let cleanupActive = null;

/**
 * Returns the HTML markup for the compact Input Check strip rendered on the Dashboard.
 */
export function inputCheckMarkup() {
  return `
    <section class="card input-check-card" id="input-check-card">
      <div class="input-check-header">
        <div>
          <h3 class="input-check-title">Input Check</h3>
          <p class="input-check-sub">Move your mouse, press a key, or use a controller — icons glow on live input.</p>
        </div>
      </div>
      <div class="input-check-grid">
        <div class="input-tile" id="input-tile-mouse">
          <div class="input-tile-icon">${MOUSE_ICON}</div>
          <div class="input-tile-meta">
            <span class="input-tile-name">Mouse</span>
            <span class="input-tile-state mono" id="input-state-mouse">Idle</span>
          </div>
        </div>

        <div class="input-tile" id="input-tile-keyboard">
          <div class="input-tile-icon">${KEYBOARD_ICON}</div>
          <div class="input-tile-meta">
            <span class="input-tile-name">Keyboard</span>
            <span class="input-tile-state mono" id="input-state-keyboard">Idle</span>
          </div>
        </div>

        <div class="input-tile" id="input-tile-gamepad">
          <div class="input-tile-icon">${GAMEPAD_ICON}</div>
          <div class="input-tile-meta">
            <span class="input-tile-name">Controller</span>
            <span class="input-tile-state mono" id="input-state-gamepad">None detected</span>
          </div>
        </div>
      </div>
    </section>
  `;
}

/**
 * Detaches any previous Input Check listeners and animation loop.
 */
export function unmountInputCheck() {
  if (typeof cleanupActive === "function") {
    cleanupActive();
    cleanupActive = null;
  }
}

/**
 * Attaches Mouse, Keyboard, and HTML5 Gamepad listeners to the rendered Dashboard strip.
 */
export function mountInputCheck(root) {
  unmountInputCheck();

  const mouseTile = root.querySelector("#input-tile-mouse");
  const mouseState = root.querySelector("#input-state-mouse");
  const keyTile = root.querySelector("#input-tile-keyboard");
  const keyState = root.querySelector("#input-state-keyboard");
  const padTile = root.querySelector("#input-tile-gamepad");
  const padState = root.querySelector("#input-state-gamepad");

  if (!mouseTile || !keyTile || !padTile) return;

  const timers = { mouse: 0, key: 0, pad: 0 };

  const flash = (tile, labelEl, text, bucket) => {
    tile.classList.add("is-active");
    if (labelEl) labelEl.textContent = text;
    if (timers[bucket]) window.clearTimeout(timers[bucket]);
    timers[bucket] = window.setTimeout(() => {
      tile.classList.remove("is-active");
      if (bucket === "pad") {
        const pads = safeGamepads();
        const connected = pads.filter(Boolean);
        if (labelEl) {
          labelEl.textContent =
            connected.length > 0 ? shortPadName(connected[0].id, connected.length) : "None detected";
        }
      } else if (labelEl) {
        labelEl.textContent = "Idle";
      }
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
    padTile.classList.toggle("is-connected", connected.length > 0);
    if (!padTile.classList.contains("is-active") && padState) {
      padState.textContent =
        connected.length > 0 ? shortPadName(connected[0].id, connected.length) : "None detected";
    }
  };

  let rafId = 0;
  const pollGamepads = () => {
    const connected = safeGamepads().filter(Boolean);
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

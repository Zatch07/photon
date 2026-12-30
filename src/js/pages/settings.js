import { api } from "../api.js";
import { openSetupModal } from "../components/setup-modal.js";
import { escapeHtml, showToast, store } from "../state.js";

const RESOLUTIONS = [
  { label: "1280 × 720 (720p)", width: 1280, height: 720 },
  { label: "1920 × 1080 (1080p)", width: 1920, height: 1080 },
  { label: "2560 × 1440 (1440p)", width: 2560, height: 1440 },
  { label: "3840 × 2160 (4K)", width: 3840, height: 2160 },
];

const FPS_OPTIONS = [30, 60, 120, 144];

const REFRESH_ICON = `<svg class="btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>`;

/**
 * Settings page: Profile, Networking (Custom Relay URL), Streaming presets,
 * and Linux PipeWire App Audio Muting exclusions.
 */
export function renderSettings(root, { rerender, updateTopbar }) {
  const s = store.settings;
  const currentRes = `${s.streaming.resolution.width}x${s.streaming.resolution.height}`;
  const excludedSet = new Set(s.excludedAudioApps || []);
  const excludedLower = new Set((s.excludedAudioApps || []).map((n) => n.toLowerCase()));

  const ua = navigator.platform || navigator.userAgent || "";
  const isWindows = /Win/i.test(ua);
  const isMac = /Mac/i.test(ua);
  const isLinux = !isWindows && !isMac;
  const combinedApps = new Map();
  for (const app of store.audioApps || []) {
    combinedApps.set(app.name, {
      name: app.name,
      meta:
        app.binary ||
        (isWindows
          ? "Active Windows audio session"
          : isMac
            ? "Running macOS app"
            : "PipeWire audio stream"),
      excluded: Boolean(app.excluded) || excludedLower.has(app.name.toLowerCase()),
    });
  }
  for (const name of excludedSet) {
    const alreadyShown = Array.from(combinedApps.keys()).some(
      (k) => k.toLowerCase() === name.toLowerCase()
    );
    if (!alreadyShown) {
      combinedApps.set(name, { name, meta: "Saved exclusion rule", excluded: true });
    }
  }
  const appRows = Array.from(combinedApps.values());
  const availableToPick = (store.audioApps || []).filter(
    (a) => !a.excluded && !excludedLower.has(a.name.toLowerCase())
  );

  root.innerHTML = `
    <div class="page-header">
      <div>
        <h1 class="page-title">Settings</h1>
        <p class="page-subtitle">Configure your profile, relay override, streaming quality, and audio capture exclusions.</p>
      </div>
    </div>

    <form id="settings-form">
      <section class="card">
        <h2 class="card-title">Profile</h2>
        <p class="card-desc">Auto-initialized from your PC hostname on first launch.</p>
        <div class="form-grid">
          <div class="field">
            <label for="setting-username">Display Username</label>
            <input
              id="setting-username"
              class="input"
              type="text"
              value="${escapeHtml(s.username)}"
              maxlength="48"
              required
            />
          </div>
          <div class="field">
            <label>Permanent EndpointId</label>
            <input class="input mono" type="text" value="${escapeHtml(store.identity.endpointId)}" readonly />
          </div>
          <div class="field">
            <label for="setting-close-behavior">When Closing Window</label>
            <select id="setting-close-behavior" class="select">
              <option value="tray" ${s.closeToTray !== false ? "selected" : ""}>Minimize to system tray (keep P2P online)</option>
              <option value="quit" ${s.closeToTray === false ? "selected" : ""}>Quit Photon completely</option>
            </select>
          </div>
          <div class="field">
            <label for="setting-notifications">Desktop Notifications</label>
            <select id="setting-notifications" class="select">
              <option value="on" ${s.desktopNotifications !== false ? "selected" : ""}>Enabled (requests, friend online, chat while hidden)</option>
              <option value="off" ${s.desktopNotifications === false ? "selected" : ""}>Muted</option>
            </select>
          </div>
          <div class="field">
            <label for="setting-autostart">Start Photon on Login</label>
            <select id="setting-autostart" class="select">
              <option value="off">Off</option>
              <option value="on">Launch automatically on login</option>
            </select>
          </div>
        </div>
      </section>

      <section class="card">
        <h2 class="card-title">Networking (iroh)</h2>
        <p class="card-desc">Uses <code>presets::N0</code> public relays and UDP hole-punching by default.</p>
        <div class="field">
          <label for="setting-relay">Custom Relay URL (optional)</label>
          <input
            id="setting-relay"
            class="input mono"
            type="url"
            placeholder="https://relay.example.com (leave blank for default N0 relays)"
            value="${escapeHtml(s.customRelayUrl || "")}"
          />
        </div>
      </section>

      <section class="card">
        <h2 class="card-title">Streaming Presets</h2>
        <p class="card-desc">Host sets resolution, FPS, and bitrate for incoming friends (also via Quick Host Quality on Dashboard). Video Codec and Mouse Mode apply on Client.</p>
        <div class="form-grid">
          <div class="field">
            <label for="setting-bitrate">Bitrate (kbps)</label>
            <input
              id="setting-bitrate"
              class="input"
              type="number"
              min="1000"
              max="150000"
              step="1000"
              value="${escapeHtml(s.streaming.bitrateKbps)}"
            />
          </div>
          <div class="field">
            <label for="setting-resolution">Resolution</label>
            <select id="setting-resolution" class="select">
              ${RESOLUTIONS.map((r) => {
                const value = `${r.width}x${r.height}`;
                return `<option value="${value}" ${value === currentRes ? "selected" : ""}>${r.label}</option>`;
              }).join("")}
            </select>
          </div>
          <div class="field">
            <label for="setting-fps">Frame Rate (FPS)</label>
            <select id="setting-fps" class="select">
              ${FPS_OPTIONS.map(
                (fps) =>
                  `<option value="${fps}" ${Number(s.streaming.fps) === fps ? "selected" : ""}>${fps} FPS</option>`
              ).join("")}
            </select>
          </div>
          <div class="field">
            <label for="setting-max-sessions">Max Connected Friends (Host)</label>
            <select id="setting-max-sessions" class="select">
              <option value="" ${!s.maxHostSessions ? "selected" : ""}>Unlimited (bandwidth-based)</option>
              ${[1, 2, 4, 6, 8, 12, 16]
                .map(
                  (n) =>
                    `<option value="${n}" ${Number(s.maxHostSessions) === n ? "selected" : ""}>${n} ${n === 1 ? "friend" : "friends"}</option>`
                )
                .join("")}
            </select>
          </div>
          <div class="field">
            <label for="setting-gamepad-mode">Host Gamepad Emulation</label>
            <select id="setting-gamepad-mode" class="select">
              <option value="auto" ${(s.gamepadMode || "auto") === "auto" ? "selected" : ""}>Auto (recommended)</option>
              <option value="x360" ${s.gamepadMode === "x360" ? "selected" : ""}>Xbox 360 / XInput (max 4 on Windows)</option>
              <option value="ds4" ${s.gamepadMode === "ds4" ? "selected" : ""}>DualShock 4 / DS4 (up to 16 players)</option>
            </select>
          </div>
          <div class="field">
            <label for="setting-mouse-mode">Client Mouse Mode</label>
            <select id="setting-mouse-mode" class="select">
              <option value="desktop" ${(s.clientMouseMode || "desktop") === "desktop" ? "selected" : ""}>Desktop Mode (visible cursor — VMs &amp; desktop)</option>
              <option value="game" ${s.clientMouseMode === "game" ? "selected" : ""}>Game Mode (relative mouse — FPS / 3D games)</option>
            </select>
          </div>
          <div class="field">
            <label for="setting-video-codec">Client Video Codec</label>
            <select id="setting-video-codec" class="select">
              <option value="auto" ${(s.clientVideoCodec || "auto") === "auto" ? "selected" : ""}>Auto (Moonlight chooses)</option>
              <option value="AV1" ${s.clientVideoCodec === "AV1" ? "selected" : ""}>AV1 (sharpest — RX 7000 / RTX 40+ / Arc)</option>
              <option value="HEVC" ${s.clientVideoCodec === "HEVC" ? "selected" : ""}>HEVC / H.265 (great quality &amp; compatibility)</option>
              <option value="H.264" ${s.clientVideoCodec === "H.264" ? "selected" : ""}>H.264 (widest compatibility)</option>
            </select>
          </div>
          <div class="field">
            <label for="setting-host-encoder">Host Video Encoder</label>
            <select id="setting-host-encoder" class="select">
              <option value="smart" ${(s.hostEncoder || "smart") === "smart" ? "selected" : ""}>Smart Auto (prefers VA-API on AMD/Intel Linux)</option>
              <option value="vaapi" ${s.hostEncoder === "vaapi" ? "selected" : ""}>VA-API (AMD / Intel Linux)</option>
              <option value="nvenc" ${s.hostEncoder === "nvenc" ? "selected" : ""}>NVENC (NVIDIA)</option>
              <option value="vulkan" ${s.hostEncoder === "vulkan" ? "selected" : ""}>Vulkan Video</option>
              <option value="software" ${s.hostEncoder === "software" ? "selected" : ""}>Software (CPU libx264)</option>
              <option value="auto" ${s.hostEncoder === "auto" ? "selected" : ""}>Auto (Sunshine default)</option>
            </select>
          </div>
          ${
            isLinux
              ? `<div class="field">
                   <label for="setting-linux-capture">Linux Capture Backend</label>
                   <select id="setting-linux-capture" class="select">
                     <option value="smart" ${(s.linuxCapture || "smart") === "smart" ? "selected" : ""}>Smart Auto (recommended)</option>
                     <option value="kms" ${s.linuxCapture === "kms" ? "selected" : ""}>KMS (real GPU — Hyprland/KDE/GNOME/X11)</option>
                     <option value="portal" ${s.linuxCapture === "portal" ? "selected" : ""}>XDG Desktop Portal (best for VMs/Wayland)</option>
                     <option value="kwin" ${s.linuxCapture === "kwin" ? "selected" : ""}>KWin (KDE Plasma)</option>
                     <option value="wlr" ${s.linuxCapture === "wlr" ? "selected" : ""}>Wayland / wlroots (wlr)</option>
                     <option value="x11" ${s.linuxCapture === "x11" ? "selected" : ""}>X11</option>
                     <option value="nvfbc" ${s.linuxCapture === "nvfbc" ? "selected" : ""}>NvFBC (NVIDIA)</option>
                     <option value="auto" ${s.linuxCapture === "auto" ? "selected" : ""}>Auto (Sunshine default)</option>
                   </select>
                 </div>`
              : ""
          }
        </div>
        ${
          isLinux
            ? `<div class="form-row" style="margin-top: 10px; align-items: center; justify-content: space-between; gap: 10px;">
                 <span class="list-item-sub">${
                   store.depStatus?.recommendedLinuxCapture
                     ? `Auto-picked: <code>${escapeHtml(store.depStatus.recommendedLinuxCapture)}</code>${
                         store.depStatus.recommendedLinuxCaptureReason
                           ? ` — ${escapeHtml(store.depStatus.recommendedLinuxCaptureReason)}`
                           : ""
                       }`
                     : `Smart Auto picks <code>kms</code> on real GPUs with <code>cap_sys_admin</code>, or <code>portal</code>/<code>x11</code> inside VMs and Wayland.`
                 }</span>
                 <button id="grant-kms-btn" class="btn btn-secondary btn-sm" type="button">Grant KMS Permission</button>
               </div>`
            : ""
        }
      </section>

      <div style="display: flex; justify-content: flex-end; margin-bottom: 16px;">
        <button class="btn btn-primary" type="submit">Save Settings</button>
      </div>
    </form>

    <section class="card">
      <div class="session-banner-top" style="margin-bottom: 6px;">
        <div>
          <h2 class="card-title">Updates</h2>
          <p class="card-desc" style="margin-bottom: 0;">
            Check upstream GitHub Releases (<code>Zatch07/photon</code>) for newer versions and install in one click.
          </p>
        </div>
        <button id="check-updates-btn" class="btn btn-secondary btn-sm" type="button">
          ${REFRESH_ICON}
          <span>Check for Updates</span>
        </button>
      </div>
      <div id="update-status-area">
        ${renderUpdateStatus(store.updateInfo)}
      </div>
    </section>

    <section class="card" id="streaming-engines-section">
      <div class="session-banner-top" style="margin-bottom: 6px;">
        <div>
          <h2 class="card-title">Streaming Engines (Sunshine &amp; Moonlight)</h2>
          <p class="card-desc" style="margin-bottom: 0;">
            Check whether Sunshine (Host) and Moonlight (Client) are installed or launch the automatic installer for your OS.
          </p>
        </div>
        <button id="check-engines-btn" class="btn btn-secondary btn-sm" type="button">
          Check &amp; Install
        </button>
      </div>
    </section>

    <section class="card">
      <div class="session-banner-top" style="margin-bottom: 8px;">
        <div>
          <h2 class="card-title">${
            isWindows
              ? "App Audio Muting"
              : isMac
                ? "App Audio Muting (macOS)"
                : "App Audio Muting (Linux PipeWire)"
          }</h2>
          <p class="card-desc" style="margin-bottom: 0;">
            ${
              isWindows
                ? "Track excluded apps. Note: Photon does not mute apps locally on Windows so you never lose Discord audio while hosting."
                : isMac
                  ? "Select running apps to exclude. Note: macOS needs BlackHole 2ch or a native Core Audio Process Tap helper to mute a specific app."
                  : "Exclude voice apps (e.g. <code>discord-canary</code>) from Sunshine's <code>photon_capture</code> sink while a loopback keeps them playing on your headphones — zero echo for friends."
            }
          </p>
        </div>
        <button id="refresh-audio-btn" class="btn btn-secondary btn-sm" type="button">
          ${REFRESH_ICON}
          <span>Refresh Apps</span>
        </button>
      </div>

      <div class="audio-tip-box">
        ${
          isWindows
            ? `<div>
                 <strong>Windows note (WASAPI Process Loopback):</strong> Photon passes the top-level PID (<code>excluded_audio_pid</code>) of the first checked app (e.g. Discord) to Sunshine so it can exclude that app tree with zero virtual drivers.
                 ${
                   store.depStatus?.sunshinePatchedAudio
                     ? `<span class="badge badge-online" style="margin-left: 6px;">Forked Sunshine ready</span>`
                     : `<div style="margin-top: 6px;">
                          If you want specific app mute toggle to work in Photon, click below to uninstall any previous Sunshine and install the forked version (<code>Zatch07/patched-Sunshine-for-windows</code>).
                        </div>
                        <div style="display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px;">
                          <button id="settings-install-patched-sunshine-btn" class="btn btn-primary btn-sm" type="button">Install Forked Sunshine</button>
                          <button id="settings-recheck-patched-sunshine-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
                        </div>`
                 }
               </div>`
            : isMac
              ? `<div>
                   <div class="form-row" style="align-items: center; gap: 10px; margin-bottom: 8px;">
                     <label class="label" for="setting-macos-audio-mode" style="margin: 0; white-space: nowrap;">Host Audio Channel</label>
                     <select id="setting-macos-audio-mode" class="select" style="flex: 1;">
                       <option value="normal" ${(s.macosAudioMode || "normal") === "normal" ? "selected" : ""}>Normal (macOS System Audio)</option>
                       <option value="blackhole" ${s.macosAudioMode === "blackhole" ? "selected" : ""}>BlackHole 2ch (Isolated — falls back to Normal if missing)</option>
                     </select>
                   </div>
                   <strong>macOS note:</strong> Uses <strong>BlackHole 2ch</strong> only when installed and selected above — otherwise Photon falls back to the normal system audio channel.
                   ${
                     store.depStatus?.blackholeInstalled
                       ? `<span class="badge badge-online" style="margin-left: 6px;">BlackHole 2ch installed</span>`
                       : `<div style="display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px;">
                            <button id="settings-install-blackhole-btn" class="btn btn-primary btn-sm" type="button">Install BlackHole 2ch</button>
                            <button id="settings-recheck-blackhole-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
                          </div>`
                   }
                   ${
                     store.depStatus?.macosInputReady
                       ? `<span class="badge badge-online" style="margin-left: 6px;">Mouse &amp; Keyboard ready</span>`
                       : `<div style="display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px;">
                            <button id="settings-grant-mac-input-btn" class="btn btn-primary btn-sm" type="button">Grant Mouse &amp; Keyboard</button>
                            <button id="settings-recheck-mac-input-btn" class="btn btn-ghost btn-sm" type="button">Re-check</button>
                          </div>`
                   }
                   <details style="margin-top: 10px;">
                     <summary style="cursor: pointer; font-weight: 600;">One-Time macOS Setup (No Discord Echo + Mouse/Keyboard Control)</summary>
                     <div style="margin-top: 8px; font-size: 12px; line-height: 1.55;">
                       <div style="font-weight: 600; margin-bottom: 4px;">A. Stop Discord echo permanently (set once)</div>
                       <ol style="margin: 0 0 10px 18px; padding: 0;">
                         <li>Install <strong>BlackHole 2ch</strong> above (if not installed yet).</li>
                         <li>Open <strong>Audio MIDI Setup</strong> → click <strong>+</strong> → <strong>Create Multi-Output Device</strong>. Check your <strong>Headphones</strong> first, then <strong>BlackHole 2ch</strong> (enable <em>Drift Correction</em> on BlackHole 2ch).</li>
                         <li>Open <strong>System Settings → Sound → Output</strong> and pick that <strong>Multi-Output Device</strong> (so games/browser go to both your headphones and the stream).</li>
                         <li>In <strong>Discord → Voice &amp; Video → Output Device</strong>, pick your <strong>real headphones</strong> directly — <em>never</em> <code>Default</code>, <code>Multi-Output Device</code>, or <code>BlackHole 2ch</code>.</li>
                         <li>Set <strong>Host Audio Channel</strong> above to <strong>BlackHole 2ch</strong>. Allow <strong>Microphone</strong> permission once when macOS asks.</li>
                       </ol>
                       <div style="font-weight: 600; margin-bottom: 4px;">B. Allow screen capture, mouse clicks &amp; keyboard</div>
                       <ol style="margin: 0 0 4px 18px; padding: 0;">
                         <li>Open <strong>System Settings → Privacy &amp; Security → Screen &amp; System Audio Recording</strong> (or <em>Screen Recording</em>). Add (<strong>+</strong>) both <code>/Applications/Photon.app</code> and <code>/opt/homebrew/bin/sunshine</code> (use <code>Cmd+Shift+G</code> to paste paths) and turn both <strong>ON</strong>.</li>
                         <li>Open <strong>Privacy &amp; Security → Device Control and Data Access</strong> (<em>macOS 27.2.1</em>; called <strong>Accessibility</strong> on macOS 26 and earlier, or <strong>System &amp; App Protection Override</strong> on 27.3+). Add both <code>/Applications/Photon.app</code> and <code>/opt/homebrew/bin/sunshine</code> and turn both <strong>ON</strong>.</li>
                         <li>If you just updated Photon, remove the old <strong>Photon</strong> entry with <strong>−</strong> first, then re-add it fresh.</li>
                         <li><strong>Quit Photon completely (<code>Cmd+Q</code>)</strong> and reopen it so macOS applies permissions.</li>
                       </ol>
                     </div>
                   </details>
                 </div>`
              : `<strong>Tip (Prevent Echo &amp; Missing Voice Audio):</strong>
               In Discord, Vesktop, TeamSpeak, or other voice/streaming apps, set the app's
               <strong>Output Device</strong> directly to your actual headphones/speakers (instead of
               <code>Default</code>). That way, when Sunshine switches the system default output sink
               while hosting, you still hear your friends clearly and they never hear themselves echoed back.`
        }
      </div>

      ${
        !isMac
          ? `<div class="list-item-sub" style="margin: -4px 0 12px 0; font-size: 11.5px; line-height: 1.45;">
               <strong>Connecting to a Mac?</strong> macOS needs <strong>BlackHole 2ch</strong> or a native
               Core Audio Process Tap helper to mute a specific app (like Discord) for the stream.
               Your friend can install BlackHole 2ch in their <strong>Settings → App Audio Muting</strong>.
             </div>`
          : ""
      }

      <div class="form-row" style="margin-bottom: 10px;">
        <select id="audio-app-select" class="select" style="flex: 1;" ${availableToPick.length === 0 ? "disabled" : ""}>
          ${
            availableToPick.length === 0
              ? `<option value="">${
                  (store.audioApps || []).length === 0
                    ? "No running audio apps detected — click Refresh Apps"
                    : "All detected apps are already listed below"
                }</option>`
              : `<option value="">Select a running app to mute…</option>` +
                availableToPick
                  .map(
                    (app) =>
                      `<option value="${escapeHtml(app.name)}">${escapeHtml(app.name)}${
                        app.binary ? ` (${escapeHtml(app.binary)})` : ""
                      }</option>`
                  )
                  .join("")
          }
        </select>
        <button id="mute-selected-app-btn" class="btn btn-primary" type="button" ${
          availableToPick.length === 0 ? "disabled" : ""
        }>Mute App</button>
      </div>

      <div class="form-row" style="margin-bottom: 12px;">
        <input
          id="audio-app-input"
          class="input"
          type="text"
          style="flex: 1;"
          placeholder="Or pre-add app name manually (e.g. discord-canary)"
        />
        <button id="add-audio-app-btn" class="btn btn-secondary" type="button">Add</button>
      </div>

      ${
        appRows.length === 0
          ? `<div class="list-item-sub">${
              isWindows
                ? "No active audio apps detected yet. Play audio in an app (e.g. Discord, Chrome) and click Refresh Apps."
                : isMac
                  ? "No apps excluded yet. Pick a running app above or type its name."
                  : "No active PipeWire streams detected yet. Play audio in an app (e.g. discord-canary) and click Refresh Apps."
            }</div>`
          : `<div class="list">
               ${appRows
                 .map(
                   (app) => `
                   <label class="checkbox-row">
                     <input
                       type="checkbox"
                       class="audio-exclude-toggle"
                       data-app="${escapeHtml(app.name)}"
                       ${app.excluded ? "checked" : ""}
                     />
                     <div class="list-item-info">
                       <span class="list-item-title">${escapeHtml(app.name)}</span>
                       <span class="list-item-sub">${escapeHtml(app.meta)}</span>
                     </div>
                   </label>`
                 )
                 .join("")}
             </div>`
      }
    </section>
  `;

  api.getAutostart?.().then((enabled) => {
    const el = root.querySelector("#setting-autostart");
    if (el) el.value = enabled ? "on" : "off";
  }).catch(() => {});

  root.querySelector("#settings-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const username = root.querySelector("#setting-username").value.trim();
    const relay = root.querySelector("#setting-relay").value.trim();
    const bitrateKbps = Number(root.querySelector("#setting-bitrate").value) || 20000;
    const [widthStr, heightStr] = root.querySelector("#setting-resolution").value.split("x");
    const fps = Number(root.querySelector("#setting-fps").value) || 60;
    const rawMax = root.querySelector("#setting-max-sessions")?.value || "";
    const maxHostSessions = rawMax ? Number(rawMax) : null;
    const gamepadMode = root.querySelector("#setting-gamepad-mode")?.value || "auto";
    const clientMouseMode =
      root.querySelector("#setting-mouse-mode")?.value || store.settings.clientMouseMode || "desktop";
    const clientVideoCodec =
      root.querySelector("#setting-video-codec")?.value || store.settings.clientVideoCodec || "auto";
    const linuxCapture =
      root.querySelector("#setting-linux-capture")?.value || store.settings.linuxCapture || "smart";
    const hostEncoder =
      root.querySelector("#setting-host-encoder")?.value || store.settings.hostEncoder || "smart";
    const macosAudioMode =
      root.querySelector("#setting-macos-audio-mode")?.value || store.settings.macosAudioMode || "normal";
    const closeToTray =
      (root.querySelector("#setting-close-behavior")?.value || "tray") !== "quit";
    const desktopNotifications =
      (root.querySelector("#setting-notifications")?.value || "on") !== "off";
    const autostartEnabled =
      (root.querySelector("#setting-autostart")?.value || "off") === "on";

    try {
      const updated = await api.updateSettings({
        username,
        customRelayUrl: relay || null,
        streaming: {
          bitrateKbps,
          resolution: { width: Number(widthStr), height: Number(heightStr) },
          fps,
        },
        excludedAudioApps: store.settings.excludedAudioApps,
        defaultMode: store.mode,
        maxHostSessions,
        gamepadMode,
        linuxCapture,
        clientMouseMode,
        clientVideoCodec,
        hostEncoder,
        macosAudioMode,
        closeToTray,
        desktopNotifications,
      });
      await api.setAutostart(autostartEnabled);
      store.settings = updated;
      store.identity.username = updated.username;
      updateTopbar();
      showToast("Settings saved.", "success");
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelector("#check-updates-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    const label = btn.querySelector("span");
    btn.disabled = true;
    btn.classList.add("is-spinning");
    if (label) label.textContent = "Checking…";
    try {
      const info = await api.checkForUpdates();
      store.updateInfo = info;
      document
        .getElementById("update-nav-dot")
        ?.classList.toggle("hidden", !info.updateAvailable);
      if (info.updateAvailable) {
        showToast(`Update v${info.latestVersion} available!`, "success");
      } else {
        showToast(`You're on the latest version (v${info.currentVersion}).`);
      }
      rerender();
    } catch (err) {
      showToast(String(err), "error");
      btn.disabled = false;
      btn.classList.remove("is-spinning");
      if (label) label.textContent = "Check for Updates";
    }
  });

  root.querySelector("#install-update-btn")?.addEventListener("click", async (e) => {
    const info = store.updateInfo;
    if (!info?.assetUrl || !info?.assetName) return;
    const btn = e.currentTarget;
    btn.disabled = true;
    btn.textContent = "Downloading…";
    try {
      const res = await api.installUpdate(info.assetUrl, info.assetName);
      showToast(res.message, "success");
    } catch (err) {
      showToast(String(err), "error");
      btn.disabled = false;
      btn.textContent = "Update Now";
    }
  });

  root.querySelector("#copy-release-url-btn")?.addEventListener("click", async () => {
    const url = store.updateInfo?.releaseUrl;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      showToast("Release URL copied.", "success");
    } catch {
      window.prompt("Release URL:", url);
    }
  });

  root.querySelector("#check-engines-btn")?.addEventListener("click", async () => {
    try {
      const status = await api.getDependencyStatus();
      store.depStatus = status;
      openSetupModal(status, (updated) => {
        store.depStatus = updated;
        updateTopbar();
        rerender();
      });
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelector("#grant-kms-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      const status = await api.grantSunshineKms();
      store.depStatus = status;
      if (status.sunshineKmsReady) {
        showToast("KMS capture permission (CAP_SYS_ADMIN) is already enabled!", "success");
        rerender();
      } else {
        showToast("Opened terminal to grant KMS permission. Enter your sudo password, then host again.", "success");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  root.querySelector("#settings-install-patched-sunshine-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      await api.installPatchedSunshine();
      showToast("PowerShell opened to remove old Sunshine and install the forked build. Click Re-check when done.", "success");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  root.querySelector("#settings-recheck-patched-sunshine-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.getDependencyStatus();
      rerender();
      if (store.depStatus?.sunshinePatchedAudio) {
        showToast("Forked Sunshine detected! Per-app audio muting is ready.", "success");
      } else {
        showToast("Forked Sunshine not detected yet. Finish installing and click Re-check.");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  root.querySelector("#setting-macos-audio-mode")?.addEventListener("change", async (e) => {
    const mode = e.currentTarget.value === "blackhole" ? "blackhole" : "normal";
    if (mode === "blackhole" && !store.depStatus?.blackholeInstalled) {
      showToast("BlackHole 2ch is not installed — Photon will use the normal audio channel until you install it.");
    }
    try {
      const updated = await api.updateSettings({ ...store.settings, macosAudioMode: mode });
      store.settings = updated;
      showToast(
        mode === "blackhole"
          ? store.depStatus?.blackholeInstalled
            ? "macOS audio channel set to BlackHole 2ch."
            : "Saved BlackHole 2ch (falls back to Normal until installed)."
          : "macOS audio channel set to Normal (System Audio).",
        "success"
      );
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelector("#settings-grant-mac-input-btn")?.addEventListener("click", async (e) => {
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

  root.querySelector("#settings-recheck-mac-input-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      store.depStatus = await api.getDependencyStatus();
      rerender();
      if (store.depStatus?.macosInputReady) {
        showToast("Mouse & Keyboard permission is ready!", "success");
      } else {
        showToast("Not granted yet. Toggle Photon ON under Device Control and Data Access / Accessibility, then quit (Cmd+Q) and reopen.");
      }
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
    }
  });

  root.querySelector("#settings-install-blackhole-btn")?.addEventListener("click", async (e) => {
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

  root.querySelector("#settings-recheck-blackhole-btn")?.addEventListener("click", async (e) => {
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

  root.querySelector("#refresh-audio-btn")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.classList.add("is-spinning");
    btn.disabled = true;
    try {
      store.audioApps = await api.listAudioApps();
      rerender();
      showToast(
        isWindows
          ? "Refreshed Windows audio sessions."
          : isMac
            ? "Refreshed running macOS apps."
            : "Refreshed PipeWire audio streams."
      );
    } catch (err) {
      showToast(String(err), "error");
      btn.classList.remove("is-spinning");
      btn.disabled = false;
    }
  });

  root.querySelector("#mute-selected-app-btn")?.addEventListener("click", async () => {
    const select = root.querySelector("#audio-app-select");
    const appName = select?.value?.trim();
    if (!appName) return;
    try {
      store.settings.excludedAudioApps = await api.setAudioAppExcluded(appName, true);
      showToast(
        isLinux
          ? `Excluded "${appName}" from stream audio.`
          : isMac
            ? `Saved "${appName}" — install BlackHole 2ch (not yet active without a Core Audio Process Tap).`
            : `Saved "${appName}" — Windows stream-only mute needs a virtual audio cable.`,
        isLinux ? "success" : undefined
      );
      rerender();
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelector("#add-audio-app-btn")?.addEventListener("click", async () => {
    const input = root.querySelector("#audio-app-input");
    const appName = input.value.trim();
    if (!appName) return;
    try {
      store.settings.excludedAudioApps = await api.setAudioAppExcluded(appName, true);
      showToast(
        isLinux
          ? `Excluded "${appName}" from capture.`
          : isMac
            ? `Saved "${appName}" — install BlackHole 2ch (not yet active without a Core Audio Process Tap).`
            : `Saved "${appName}" — Windows stream-only mute needs a virtual audio cable.`,
        isLinux ? "success" : undefined
      );
      rerender();
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  root.querySelectorAll(".audio-exclude-toggle").forEach((checkbox) => {
    checkbox.addEventListener("change", async () => {
      const appName = checkbox.getAttribute("data-app");
      try {
        store.settings.excludedAudioApps = await api.setAudioAppExcluded(appName, checkbox.checked);
        showToast(
          checkbox.checked
            ? isLinux
              ? `Excluded "${appName}" from capture.`
              : isMac
                ? `Saved "${appName}" — install BlackHole 2ch (not yet active without a Core Audio Process Tap).`
                : `Saved "${appName}" — Windows stream-only mute needs a virtual audio cable.`
            : `Removed "${appName}" from exclusion list.`
        );
        rerender();
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });
}

function renderUpdateStatus(info) {
  if (!info) {
    return `<div class="list-item-sub" style="margin-top: 8px;">Click Check for Updates to query the latest release on GitHub.</div>`;
  }

  if (!info.updateAvailable) {
    return `
      <div class="list-item" style="margin-top: 10px;">
        <div class="list-item-info">
          <span class="list-item-title">Photon <span class="mono">v${escapeHtml(info.currentVersion)}</span></span>
          <span class="list-item-sub">Latest published release: <span class="mono">v${escapeHtml(info.latestVersion)}</span></span>
        </div>
        <span class="badge badge-online">Up to date</span>
      </div>
    `;
  }

  const sizeMb = info.assetSizeBytes
    ? ` (${(info.assetSizeBytes / (1024 * 1024)).toFixed(1)} MB)`
    : "";

  return `
    <div class="list-item" style="margin-top: 10px; align-items: flex-start;">
      <div class="list-item-info">
        <span class="list-item-title">
          Update available: <span class="mono">v${escapeHtml(info.currentVersion)}</span> → <span class="mono">v${escapeHtml(info.latestVersion)}</span>
        </span>
        <span class="list-item-sub mono">
          ${info.assetName ? `${escapeHtml(info.assetName)}${escapeHtml(sizeMb)}` : "No matching auto-installer found for this OS"}
        </span>
      </div>
      <div class="list-item-actions">
        <button id="copy-release-url-btn" class="btn btn-ghost btn-sm" type="button">Copy Link</button>
        ${
          info.assetUrl && info.assetName
            ? `<button id="install-update-btn" class="btn btn-primary btn-sm" type="button">Update Now</button>`
            : ""
        }
      </div>
    </div>
  `;
}

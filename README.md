# Photon

**Lightweight, private, friends-only P2P game streaming** — a Parsec alternative built in **Rust** and **Tauri v2**, combining **iroh** (`v1.7.0` QUIC P2P + **BBR3**), **Sunshine** (host encoder), and **Moonlight** (client decoder) into a single desktop app.

No accounts, no port forwarding, no VPN setup, no public server browser, and no random PCs on your network.

> **Status: Public Beta (`v0.4.14`)** — Works great for Windows ↔ Windows and Windows ↔ CachyOS/Arch (tested live over the internet at **~26 ms Direct UDP / 0% packet loss**), while some platforms and edge cases still need community testing. **PRs and [GitHub Issues](https://github.com/Zatch07/photon/issues) are warmly welcome!**

---

## Why Photon Exists

> When people say *"Sunshine and Moonlight just work,"* they're usually doing one of three things: playing on the **same home Wi-Fi**, **port-forwarding their router** (which only works if your ISP gives you a public IP — most ISPs don't), or putting **Tailscale / ZeroTier** underneath so both PCs act like they're in the same house. And almost all of them still had to manually install Sunshine, set KMS permissions on Linux, pick the encoder, fix Discord audio, and type a pairing PIN — they just only talk about the fun part once it's done.
>
> With **Photon**, we're doing the much harder version: **no port-forwarding, no Tailscale account, no manual pairing PIN, no manual Sunshine config**, working on both **Windows** and **CachyOS**. On top of that, we're wrapping Sunshine's super-picky, real-time video packets inside an **`iroh` QUIC tunnel** that sometimes falls back to a free overseas relay server instead of going straight PC-to-PC. Normal raw UDP is forgiving on home Wi-Fi; stuffing 30–60 FPS video through an encrypted tunnel across two different ISPs is where things get fragile.
>
> That's where this repository solves everything and gives you a **one-click way to connect with your friends or your workstations** — with minimal latency (in live cross-city testing, **~26 ms Direct UDP**, sometimes even better than Parsec!).

---

## What Works Right Now (`v0.4.14`)

### Networking & Transport
- **Strict Friends-Only Privacy:** Generates a permanent cryptographic `iroh::SecretKey` / `EndpointId` on first launch. Unknown peers are rejected — Photon never scans your LAN or exposes your IP to strangers.
- **Zero Port Forwarding (`iroh` v1.7.0 + `BBR3`):** Uses `presets::N0` relays and UDP hole-punching to establish direct PC-to-PC QUIC connections, tuned with **BBR3 congestion control** (`noq-proto`) so real-internet packet loss doesn't collapse stream bitrate.
- **Optional Custom Relay URL:** Override `presets::N0` in Settings to self-host a closer `iroh-relay` (helpful for strict CGNAT/symmetric NAT).
- **Low-Latency Split Transport:**
  - **TCP (`47984`, `47989`, `48010`)** over bidirectional QUIC streams.
  - **UDP (`47998`–`48000`, `48002`, `48010`)** over **unreliable QUIC datagrams** (`--packet-size 1024`) to avoid TCP head-of-line blocking.
- **Live Telemetry & Path Diagnostics:** Real-time **`Direct UDP` / `Relayed`** badge, RTT ping, `↓/↑ Mbps` throughput, instant per-friend **Ping Check**, and `INFO`/`WARN` logging of path selection, packet loss, and `max_datagram_size` drops.

### Streaming, Quality & Codecs
- **Host-Controlled Quality (Parsec-Style):** The **Host** sets resolution (`720p` / `1080p` / `1440p`), FPS (`30` / `60` / `120`), and bitrate (`10`–`150 Mbps`) — including animated **Quick Host Quality** pills right on the Host Dashboard. Backwards compatible with older Hosts.
- **Per-Friend Stream Quality Overrides:** Override resolution, FPS, and bitrate specifically for each saved friend right inside **Friends → Saved Friends → Stream Quality**.
- **Client Video Codec Selector:** Pick **`Auto`**, **`AV1`**, **`HEVC`**, or **`H.264`** directly in Settings (verified working on **RTX 4070 SUPER ↔ RX 7800 XT**).
- **Smart Auto Linux Capture & Encoder:**
  - Detects real GPUs vs. VMs (VMware/VirtIO/VirtualBox/QEMU), Wayland/X11 compositors, and `cap_sys_admin` capability.
  - Automatically picks **`kms`** on real GPUs with `cap_sys_admin` (fixes Hyprland/Wayland black screens & freezes) and **`vaapi`** on real AMD/Intel Linux GPUs (avoids RADV Vulkan black frames).
- **Client Mouse Mode (`Desktop` / `Game`):** 1-click toggle between `--absolute-mouse` (visible cursor for desktop & VMs) and `--no-absolute-mouse` (relative mouse-look for FPS/3D games).
- **Automated Pairing (Zero Manual PINs):** Uses Sunshine's local `127.0.0.1:47990` HTTPS API to auto-approve pairing requests, clears stale entries via `/api/clients/unpair`, deduplicates `sunshine_state.json`, and keeps isolated per-friend `portable.dat` Moonlight profiles so repeat connects skip re-pairing.
- **On-Demand Engine Lifecycle:** Starts Sunshine only on accepted session requests (never idles in the background), hides background `sunshine.exe` console windows on Windows, handles concurrent connect requests without self-killing Sunshine, and tears everything down cleanly on disconnect or quit.

### Multi-Friend Co-op & Input
- **Multi-Connect (Unlimited Default / Optional Cap):** Multiple friends can connect simultaneously to one Host (default **Unlimited**, optional `1`–`16` cap in Settings) with per-peer `Disconnect`, `Disconnect All`, and serialized pairing.
- **Co-op Player Slot Badges (`P1`, `P2`, `P3`, …):** Assigns the lowest free 1-based slot on connect and frees it on disconnect, shown on both the Dashboard session banner and Input Check.
- **Live Host Input Check:** Shows live remote **Mouse / Keyboard / Controller** activity from connected Clients over the encrypted QUIC tunnel (boolean-only bitmask — zero keylogging).
- **Gamepad Emulation Mode:** Choose `Auto`, `Xbox 360 (x360)`, or `DualShock 4 (ds4)` in Settings (Windows `ViGEmBus` + Linux `uinput`).
- **Mid-Session Permission Toggles:** Clickable **Gamepad / Mouse / Keyboard** pills right on the Host's active session banner (reloads Sunshine cleanly in ~2–3s while keeping Photon sessions alive).
- **Trusted Auto-Accept & Saved Default Permissions:** Mark trusted friends to auto-connect with their saved input permissions.

### Audio & Quality of Life
- **Linux PipeWire Stream-Only Audio Exclusion:** Creates a temporary `photon_capture` null sink + `module-loopback` via `pactl`, sets Sunshine's **`audio_sink = photon_capture`**, and passes **`--audio-on-host`** — so *you* hear both Discord and games while *friends* hear game audio only, and your default speakers are never hijacked to `sink-sunshine-stereo`.
- **Windows Safe Audio Behavior:** Does **not** mute Discord locally via WASAPI (fixes missing voice chat for Windows Hosts); case-insensitive exclusion UI & cleanup.
- **In-App KMS Permission Prompt (Linux):** Automatically prompts on startup and on the Host Dashboard if native Sunshine is missing `cap_sys_admin`, with a **`Grant in Terminal`** button (supports `$TERMINAL`, `konsole`, `kitty`, `alacritty`, `ghostty`, `wezterm`, `gnome-terminal`, `xfce4-terminal`, `cosmic-term`, `foot`, `xterm`) and live `getcap` verification.
- **Missing-Dependencies Guard:** Topbar pill (`Missing: Sunshine, Moonlight…`), Dashboard banner (**`Must install dependencies in Settings → Streaming Engines`**), and connect-time setup prompt.
- **Focus-Aware Clickable Desktop Notifications:** Notifies only when Photon is unfocused/hidden; clicking a notification brings Photon right to the pending Approve / Deny request.
- **Persistent Incoming Request Banner:** Dashboard **Review & Accept** fallback banner if a modal is dismissed or missed.
- **System Tray + Close Behavior Option:** Choose **Minimize to system tray** or **Quit Photon completely** in Settings.
- **Start Photon on Login:** Zero-dependency native autostart for Windows (`HKCU\...\Run`), Linux (`~/.config/autostart/photon.desktop`), and macOS (`~/Library/LaunchAgents`).
- **Encrypted Quick Chat / Clipboard Share:** Send room codes or links directly over the active QUIC tunnel (broadcasts to all friends in co-op).
- **Custom Friend Nicknames:** Set local nicknames on incoming requests or saved friends without them getting overwritten by presence pings.
- **One-Click Updates:** Checks GitHub Releases; on Arch/CachyOS and Ubuntu/Debian, uses **`pkexec`** for a native GUI password prompt (`pacman -U --noconfirm` / `apt install -y`) with automatic Photon relaunch (falling back to `$TERMINAL`).
- **Pre-Flight Port Conflict Detection:** Detects standalone `SunshineService` on Windows with a **1-click `Stop Background Sunshine`** button.
- **Live Logs Tab:** Captures Rust, Sunshine, and Moonlight output in real time with filters, copy, and rotating `photon.log`.

---

## Known Bugs, Untested Platforms & Beta Limitations

Photon is **not in a final/perfect 1.0 state yet** — it's solid for beta testing between friends on **Windows ↔ Windows** and **Windows ↔ CachyOS/Arch**, with the following known gaps and untested areas:

### Not Yet Tested Live
- [ ] **macOS Hosting & Client** (`aarch64.dmg` builds in CI, but neither hosting nor client streaming has been tested on real Apple Silicon hardware yet).
- [ ] **Linux ↔ Linux connections** (e.g., CachyOS ↔ CachyOS or Arch ↔ Ubuntu).
- [ ] **Ubuntu / Debian native `.deb` & `.AppImage` live testing** (including `pkexec apt install` self-update).
- [ ] **Flatpak Sunshine/Moonlight launching** (`flatpak run` isn't wired up in `src-tauri/src/sidecar/mod.rs` yet).
- [ ] **Multi-controller stress testing** with 3–4+ simultaneous friends using DS4 / `uinput` gamepads (note: Windows XInput caps Xbox 360 pads at 4; DS4 / `uinput` support more).
- [ ] **Dual-GPU Linux KMS selection** on laptops/desktops with NVIDIA + Intel or AMD + Intel combos where Sunshine might probe the secondary GPU.
- [ ] **AMD/Intel/NVIDIA `AV1` hardware encoding across all drivers** (verified supported on RX 7800 XT + RTX 4070 SUPER; older GPUs should use `HEVC` or `H.264`).

### Known Bugs & Platform Limitations
- **Windows per-app stream-only audio:** Sunshine captures the whole Windows audio output endpoint, so Photon cannot mute a single app *only* for the stream on Windows without silencing it locally for the Host too. Use a separate output device (e.g., **VB-Cable**, **SteelSeries Sonar**, or **VoiceMeeter**) for stream-only Discord exclusion on Windows.
- **Linux Discord echo when exclusions are enabled:** When PipeWire audio exclusion is active, Sunshine still switches the OS default sink to `photon_capture` (upstream Sunshine behavior). Setting Discord/Vesktop's **Output Device** directly to your actual headphones prevents echo completely.
- **Relay fallback / strict CGNAT:** If UDP hole-punching fails between two ISPs, traffic falls back to free overseas `presets::N0` relays (higher latency and lower throughput than Direct UDP). Self-hosting a closer `iroh-relay` via **Custom Relay URL** is the fix when stuck on `Relayed`.
- **Occasional brief uplink dips:** Transient ISP congestion/packet loss spikes can briefly drop framerate/bitrate before BBR3 recovers.
- **Mid-session permission toggle reload:** Upstream Sunshine reads `mouse` / `keyboard` / `controller` only at startup, so toggling permissions mid-session performs a ~2–3 second Sunshine reload globally across all connected friends.
- **Player slot badges (`P1`, `P2`, …):** Reflect Photon's connection join order — games/Windows can still reorder XInput slots if a physical controller is already plugged into slot 1 on the Host.
- **macOS per-app audio & Gatekeeper:** True per-app audio muting on macOS needs BlackHole 2ch or a future Core Audio Process Tap helper (macOS 14.2+); builds are not Apple-notarized yet.
- **No Ed25519 signed auto-updates yet** (currently verifies GitHub download origin URLs; `tauri-plugin-updater` signing is planned).
- **Cursor hotkey (`Ctrl+Alt+Shift+C`):** Moonlight has no CLI flag for toggling local/remote cursor visibility (runtime hotkey only).
- **Notification clicks on Linux:** Depends on the desktop's notification daemon reporting `ActionInvoked` (works on most modern daemons like KDE, GNOME, dunst, mako, swaync).
- **No AUR / `winget` / Homebrew package listings yet** (installers are currently served from GitHub Releases).

### Contributing
If you test Photon on **macOS**, **Ubuntu/Debian**, **Fedora**, **Arch/Hyprland**, or **multi-player co-op** and run into anything — **please [open an issue](https://github.com/Zatch07/photon/issues)** with your OS, GPU, and the relevant lines from the **Logs** tab (`Tunnel path selected`, `Tunnel stats`, and Sunshine capture/encoder lines help a ton!). **Pull requests are very welcome** so we can polish this toward `v1.0`.

---

## How It Works

```mermaid
flowchart LR
    M["Moonlight (127.0.0.1)<br/>Isolated portable.dat profile"] <-->|TCP + UDP| CT["Photon Client Tunnel<br/>/stream-app/tunnel/1"]
    CT <-->|"iroh QUIC + BBR3 (Direct / Relay)<br/>TCP: streams · UDP: datagrams"| HT["Photon Host Tunnel<br/>/stream-app/tunnel/1"]
    HT <-->|127.0.0.1| S["Sunshine (127.0.0.1)<br/>NVENC / AMF / QSV / VAAPI"]

    UI["Photon Control Plane<br/>/stream-app/control/1"] -.->|"FriendRequest · PresencePing<br/>SessionRequest · Host Quality · Auto-PIN"| HT
```

---

## Download & Install

Grab the latest installer for your OS from **[Releases](https://github.com/Zatch07/photon/releases)**. On first launch, Photon checks for **Sunshine**, **Moonlight**, gamepad support, and (on Linux) KMS capture permission.

### Windows (10 / 11)
1. Download and run `Photon_*_x64-setup.exe` *(recommended)* or `.msi`.
2. Let the setup wizard install **Sunshine**, **Moonlight**, and **ViGEmBus** (for Host gamepads) via `winget`.
3. If you previously installed official Sunshine, Photon detects its background `SunshineService` (ports `47984`/`47989`/`48010`) and shows a **`Stop Background Sunshine`** button — or stop it manually in **Admin PowerShell**:
   ```powershell
   Stop-Service SunshineService -Force
   Set-Service SunshineService -StartupType Manual
   ```

### Arch Linux / CachyOS
1. Download `photon-bin-*-x86_64.pkg.tar.zst` and install with:
   ```sh
   sudo pacman -U photon-bin-*.pkg.tar.zst
   ```
2. Install Sunshine and Moonlight (or let Photon's setup wizard run it for you):
   - **CachyOS:** `paru -S --needed sunshine moonlight-qt` (or `sudo pacman -S --needed sunshine moonlight-qt`)
   - **Arch Linux:** `sudo pacman -S --needed moonlight-qt` and `paru -S --needed sunshine` (or `yay -S --needed sunshine`)
3. **Grant KMS permission (recommended for Hyprland / Wayland):** Click **`Grant in Terminal`** when Photon prompts you (or run manually):
   ```sh
   sudo setcap cap_sys_admin+p "$(readlink -f "$(command -v sunshine)")"
   getcap "$(readlink -f "$(command -v sunshine)")"
   ```
4. **PipeWire Audio Exclusion:** Uses `pipewire` + `pipewire-pulse` (`pactl`), installed by default on Arch and CachyOS.
5. **Updates:** Clicking **Install Update** in Settings uses `pkexec pacman -U --noconfirm` with a native GUI password prompt and relaunches Photon automatically.

### Ubuntu / Debian
1. Download `Photon_*_amd64.deb` (or `.AppImage`):
   ```sh
   sudo apt install ./Photon_*_amd64.deb
   ```
2. Note: Native system binaries of Sunshine and Moonlight are currently required for automatic spawning (`flatpak run` support is planned).

### macOS (Apple Silicon — *Untested*)
1. Download `Photon_*_aarch64.dmg` and drag **Photon** to **Applications**.
2. Install Sunshine and Moonlight via Homebrew (or Photon's setup wizard):
   ```sh
   brew install lizardbyte/homebrew/sunshine
   brew install --cask moonlight
   ```

---

## Connecting Two PCs

1. **Add each other once:** Copy your Friend Code (`EndpointId`) from the top bar → send it to your friend → paste theirs in **Friends** → **Send Request** → accept on the other PC.
2. **Host PC:** Switch the top bar to **Host**. Pick your desired quality with **Quick Host Quality** on the Dashboard (or set a custom override per friend in **Friends → Stream Quality**).
3. **Client PC:** Switch the top bar to **Client**, pick your preferred **Client Video Codec** (`Auto` / `AV1` / `HEVC` / `H.264`) and **Mouse Mode** (`Desktop` / `Game`), find your online friend, and click **`Request Session`**.
4. **Host PC:** Review the popup (or click the **Incoming Session Request** banner / desktop notification), toggle **Gamepad / Mouse / Keyboard**, and click **`Accept Session`**.
5. **Stream launches automatically** using the Host's quality settings, inside an isolated per-friend profile.

---

## Per-App Audio Muting Comparison

| OS | Method | Host still hears excluded app? | Extra driver needed? |
| --- | --- | :---: | :---: |
| **Linux (Arch / CachyOS / Ubuntu)** | PipeWire `photon_capture` null sink + `module-loopback` (`pactl`) + `audio_sink` | **Yes** *(zero echo for friends)* | No |
| **Windows** | Disabled local mute (keeps Discord audible to Host; avoids WASAPI silencing locally) | **Yes** *(not excluded from stream without virtual cable)* | VB-Cable / Sonar / VoiceMeeter for stream-only exclusion |
| **macOS** | Running `.app` listing only *(Core Audio Tap planned)* | — | BlackHole 2ch (manual) |

> **Tip (Prevent Echo & Missing Voice Audio on Linux):** In Discord, Vesktop, TeamSpeak, or other voice/streaming apps, set the app's **Output Device** directly to your actual headphones/speakers instead of `Default` so friends never hear themselves echoed back when PipeWire exclusion is enabled.

---

## Troubleshooting

- **Still image / choppy stream over the internet:** Open **Logs** and look for `Tunnel path selected`. If it says `path=relay`, lower bitrate to `8–10 Mbps` (or self-host a closer `iroh-relay`). If it says `path=direct`, check `lost_packets_delta` and `dropped oversized`.
- **`Failed to bind local TCP 47984` / `os error 10013` (Windows):** Stop standalone `SunshineService` via the Dashboard **`Stop Background Sunshine`** button or Admin PowerShell.
- **Hyprland / Wayland black screen or freeze after 2s:** Make sure `cap_sys_admin=p` is granted on Sunshine (**`Grant in Terminal`**) and leave both **Linux Capture Backend** and **Host Video Encoder** on **`Smart Auto`**.
- **Check live logs:** Open the **Logs** tab in Photon (or read `%APPDATA%\dev.photon.streaming\photon.log` on Windows / `~/.local/share/dev.photon.streaming/photon.log` on Linux).
- **Gamepads don't respond on Windows Host:** Install **ViGEmBus** and restart Sunshine/Photon.

---

## Building From Source

### Prerequisites
- **Rust** >= 1.92 (`rustup`)
- **Node.js** >= 20
- **Windows:** Visual Studio 2022 Build Tools (`Desktop development with C++`)
- **Linux:** `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `libssl-dev`, `libgtk-3-dev`
- Placeholder or real sidecar binaries in `src-tauri/binaries/` (see [src-tauri/binaries/README.md](src-tauri/binaries/README.md))

### Run, Test & Build
```sh
npm install
npm run tauri dev                                      # Development build
cargo test --offline --manifest-path src-tauri/Cargo.toml   # Unit tests (10/10)
npm run tauri build                                    # Production installer
```

---

## Security Model

- **End-to-end encrypted P2P** via `iroh` QUIC (TLS 1.3 authenticated by each peer's cryptographic `EndpointId`).
- **Sender verification:** JSON `endpoint_id` claims are verified against the QUIC connection's authenticated `remote_id()`.
- **Strict whitelist:** Incoming control and tunnel connections from non-friends are rejected.
- **Least-privilege UI:** Tauri capabilities disallow direct shell execution from the frontend; processes are spawned only from Rust.
- **Local-only Sunshine binding:** `bind_address = 127.0.0.1`, `upnp = disabled`, and `/api/pin` auto-approval restricted to loopback addresses.

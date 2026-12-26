# Photon

**Lightweight, private, friends-only P2P game streaming** — a Parsec alternative built in **Rust** and **Tauri v2**, combining **iroh** (QUIC P2P networking), **Sunshine** (host encoder), and **Moonlight** (client decoder) into a single desktop app.

No accounts, no port forwarding, no public server browser, and no random PCs on your network.

---

## Highlights

- **Strict Friends-Only Privacy:** Generates a permanent cryptographic `iroh::SecretKey` / `EndpointId` on first launch. Unknown peers are dropped unless they send an explicit Friend Request — Photon never scans your LAN or exposes your IP to strangers.
- **Zero Port Forwarding (`iroh` v1.7.0 QUIC):** Uses `presets::N0` relays and automatic UDP hole-punching to establish direct PC-to-PC QUIC connections, with an optional **Custom Relay URL** override in Settings for self-hosting `iroh-relay`.
- **Low-Latency Split Transport:**
  - **TCP (`47984`, `47989`, `48010`)** forwarded over bidirectional QUIC streams.
  - **UDP (`47998`–`48000`, `48002`, `48010`)** forwarded over **unreliable QUIC datagrams** (no TCP head-of-line blocking lag) with `--packet-size 1024`.
- **One-Way Client → Host Control:** Friends in **Client** mode request access; the **Host** approves or declines with **Gamepad**, **Mouse**, and **Keyboard** permission toggles enforced directly in Sunshine's config.
- **On-Demand Engine Lifecycle & Fast Repeat Connects:**
  - Spawns Sunshine only when a Host accepts a session request (never idles in the background), and tears it down cleanly on disconnect, mode switch, or exit.
  - Runs Moonlight inside an **isolated per-friend `portable.dat` profile** so your personal Moonlight config is untouched, different friends never collide over `127.0.0.1`, and already-paired friends skip re-pairing automatically (with self-healing re-pair fallback).
- **Automated Pairing (Zero Manual PINs):** Uses Sunshine's local `127.0.0.1:47990` HTTPS API to auto-approve pairing requests, cleans stale in-memory entries via `/api/clients/unpair`, deduplicates `sunshine_state.json`, and closes Moonlight's blocking pairing dialog automatically.
- **Per-App Audio Muting / Exclusion:**
  - **Linux (PipeWire / `pipewire-pulse`):** True stream-only exclusion via `photon_capture` + `module-loopback` — *you* still hear `discord-canary` and your game, while *friends* hear only game audio (zero voice echo). Automatically restores your audio graph on disconnect.
  - **Windows (WASAPI):** Native Core Audio per-app session muting (zero drivers, zero Admin) that automatically unmutes when hosting ends or Photon exits.
  - **macOS:** Lists running `.app` bundles cleanly (true per-app muting requires BlackHole 2ch or a future Core Audio Process Tap helper).
- **Built-In Safety & Diagnostics:**
  - Pre-flight port & `SunshineService` conflict detection with a **1-click `Stop Background Sunshine`** banner.
  - Mode toggle locked while connected so sessions can't be disrupted accidentally.
  - Clean teardown of Photon-managed Sunshine/Moonlight processes on disconnect, mode switch, and exit.
  - Live **Logs** tab (with filters, copy, and rotating `photon.log`) capturing Rust, Sunshine, and Moonlight output.
  - One-click **Updates** checker backed by GitHub Releases.
- **Multi-Friend Co-op (`multi-connect` branch):** Supports up to **4 simultaneous friends** per Host (matching XInput's 4-controller limit) with shared input permissions, per-peer `Disconnect`, `Disconnect All`, and serialized pairing.

---

## How It Works

```mermaid
flowchart LR
    M["Moonlight (127.0.0.1)<br/>Isolated portable.dat profile"] <-->|TCP + UDP| CT["Photon Client Tunnel<br/>/stream-app/tunnel/1"]
    CT <-->|"iroh QUIC (P2P / Relay)<br/>TCP: streams · UDP: datagrams"| HT["Photon Host Tunnel<br/>/stream-app/tunnel/1"]
    HT <-->|127.0.0.1| S["Sunshine (127.0.0.1)<br/>NVENC / AMF / QSV / VAAPI"]

    UI["Photon Control Plane<br/>/stream-app/control/1"] -.->|"FriendRequest · PresencePing<br/>SessionRequest · Auto-PIN"| HT
```

---

## Download & Install

Grab the installer for your OS from the **[Releases](https://github.com/Zatch07/photon/releases)** tab (for preview builds of the `multi-connect` branch, download from **Actions → `multi-connect` run → Artifacts**).

On first launch, Photon checks whether **Sunshine** and **Moonlight** are installed and offers a guided one-click installer for your OS.

### Windows (10 / 11)
1. Download and run `Photon_*_x64-setup.exe` *(recommended)* or `.msi`.
2. Let the installer (or Photon's setup wizard) install **Sunshine** and **Moonlight** via `winget`.
3. **Important if you previously installed official Sunshine:** Its background `SunshineService` holds ports `47984`/`47989`/`48010`. Photon detects this automatically and shows a **`Stop Background Sunshine`** button (triggers one standard UAC prompt to stop it and set startup to **Manual** permanently).
   - Or manually in **PowerShell as Administrator**:
     ```powershell
     Stop-Service SunshineService -Force
     Set-Service SunshineService -StartupType Manual
     ```
4. **Gamepads (Host):** Install **ViGEmBus** if you want friends' controllers to work on Windows Hosts.

### Arch Linux / CachyOS
1. Download `photon-bin-*-x86_64.pkg.tar.zst` and install with:
   ```sh
   sudo pacman -U photon-bin-*.pkg.tar.zst
   ```
2. Install Sunshine and Moonlight if not already installed:
   - **CachyOS:** `paru -S --needed sunshine moonlight-qt` (or `sudo pacman -S --needed sunshine moonlight-qt`)
   - **Arch Linux:** `sudo pacman -S --needed moonlight-qt` and `paru -S --needed sunshine` (or `yay -S --needed sunshine`)
3. **PipeWire Audio Exclusion:** Uses `pipewire` + `pipewire-pulse` (`pactl`), already installed by default on Arch and CachyOS.
4. **Gamepads (Host):** Linux `uinput` works natively out of the box (ensure your user is in the `input` group if needed).

### Ubuntu / Debian
1. Download `Photon_*_amd64.deb` (or `.AppImage`):
   ```sh
   sudo apt install ./Photon_*_amd64.deb
   ```
2. Note: Native system binaries of Sunshine and Moonlight are currently required for automatic spawning (`flatpak run` launching is on the roadmap).

### macOS (Apple Silicon)
1. Download `Photon_*_aarch64.dmg` and drag **Photon** to **Applications**.
2. Install Sunshine and Moonlight via Homebrew (or Photon's setup wizard):
   ```sh
   brew install lizardbyte/homebrew/sunshine
   brew install --cask moonlight
   ```
3. Note: True per-app audio muting on macOS requires BlackHole 2ch or a future macOS 14.2+ Core Audio Process Tap helper.

---

## Connecting Two PCs

1. **Add each other once:** Copy your Friend Code (`EndpointId`) from the top bar → send it to your friend → paste theirs in **Friends** → **Send Request** → accept on the other PC.
2. **Host PC:** Toggle the top bar to **Host**. Sunshine starts automatically when you accept a connection request.
3. **Client PC:** Toggle the top bar to **Client**. Find your online friend on the **Dashboard** and click **`Request Session`**.
4. **Host PC:** Review the popup modal, toggle **Gamepad / Mouse / Keyboard** permissions, and click **`Accept Session`** once.
5. **Stream starts automatically:** Photon pairs in an isolated profile, closes the pairing dialog on its own, and launches Moonlight straight into your Host's desktop. Repeat sessions skip re-pairing and connect in **~3–5 seconds**.

---

## Per-App Audio Muting Comparison

| OS | Method | Host still hears excluded app? | Extra driver needed? |
| --- | --- | :---: | :---: |
| **Linux (Arch / CachyOS / Ubuntu)** | PipeWire `photon_capture` null sink + `module-loopback` (`pactl`) | **Yes** *(zero echo for friends)* | No |
| **Windows** | WASAPI `ISimpleAudioVolume` session mute (auto-restored on exit) | No *(muted locally while hosting)* | No |
| **macOS** | Running `.app` listing only *(Core Audio Tap planned)* | — | BlackHole 2ch (manual) |

Configure apps in **Settings → App Audio Muting** using the running-app dropdown or manual text input (for example, `discord-canary` matches `Discord Canary`, `DiscordCanary`, and `/usr/lib/discord-canary/DiscordCanary`).

> **Tip (Prevent Echo & Missing Voice Audio):** In Discord, Vesktop, TeamSpeak, or other voice/streaming apps, set the app's **Output Device** directly to your actual headphones/speakers instead of `Default`. That prevents Sunshine's virtual sink from hijacking your voice chat — so you keep hearing your friends clearly and they never hear themselves echoed back.

---

## Troubleshooting

- **`Failed to bind local TCP 47984` / `os error 10013` (Windows):** Standalone `SunshineService` is running. Click **`Stop Background Sunshine`** on the Dashboard banner (or stop it in Admin PowerShell as shown above).
- **Check live diagnostics:** Open the **Logs** tab inside Photon (or read `%APPDATA%\dev.photon.streaming\photon.log` on Windows / `~/.local/share/dev.photon.streaming/photon.log` on Linux).
- **Gamepads don't respond on Windows Host:** Install **ViGEmBus** and restart Sunshine/Photon.
- **Can't switch Host ↔ Client:** Disconnect any active session first — mode switching is locked while connected.

---

## Building From Source

### Prerequisites
- **Rust** >= 1.92 (`rustup`)
- **Node.js** >= 20
- **Windows:** Visual Studio 2022 Build Tools (`Desktop development with C++`)
- **Linux:** `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `libssl-dev`, `libgtk-3-dev`
- Placeholder or real sidecar binaries in `src-tauri/binaries/` (see [src-tauri/binaries/README.md](src-tauri/binaries/README.md))

### Run & Build
```sh
npm install
npm run tauri dev      # Development build
npm run tauri build    # Production installer for your OS
```

### Run Unit Tests
```sh
cargo test --offline --manifest-path src-tauri/Cargo.toml
```

---

## Roadmap & Known Limitations

- [ ] **Linux Flatpak launching:** Wire `flatpak run` in `src-tauri/src/sidecar/mod.rs` for Ubuntu/Debian Flatpak users.
- [ ] **Live Arch ↔ Windows validation** of `v0.1.18` and the `multi-connect` branch.
- [ ] **Windows portable Sunshine ZIP:** Avoid creating `SunshineService` entirely on fresh Windows installs.
- [ ] **macOS Core Audio Process Tap helper** (macOS 14.2+) for native per-app audio muting.
- [ ] **Signed auto-updates** (Ed25519 verification via `tauri-plugin-updater`).

---

## Security Model

- **End-to-end encrypted P2P** via `iroh` QUIC (TLS 1.3 authenticated by each peer's cryptographic `EndpointId`).
- **Sender verification:** JSON `endpoint_id` claims are verified against the QUIC connection's authenticated `remote_id()`.
- **Strict whitelist:** Incoming control and tunnel connections from non-friends are rejected.
- **Least-privilege UI:** Tauri capabilities disallow direct shell execution from the frontend; processes are spawned only from Rust.
- **Local-only Sunshine binding:** `bind_address = 127.0.0.1`, `upnp = disabled`, and `/api/pin` auto-approval restricted to loopback addresses.

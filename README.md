<div align="center">

# ⚡ Photon

**Open-source, friends-only P2P game streaming with native Linux host support.**  
*Like Parsec — no accounts, no port-forwarding, no Tailscale, no random PCs on your network.*

[![Latest Release](https://img.shields.io/github/v/release/Zatch07/photon?include_prereleases&style=flat-square&color=blue)](https://github.com/Zatch07/photon/releases)
[![Downloads](https://img.shields.io/github/downloads/Zatch07/photon/total?style=flat-square&color=brightgreen)](https://github.com/Zatch07/photon/releases)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS%20(beta)-lightgrey?style=flat-square)](https://github.com/Zatch07/photon/releases)
[![Built with Rust & Tauri](https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%20v2-orange?style=flat-square)](https://v2.tauri.app/)

[Install](#install) • [How to Connect](#how-to-connect) • [Features](#features) • [Technical Details](#technical-details) • [Report a Bug](https://github.com/Zatch07/photon/issues)

</div>

> **Beta (`v0.4.16`):** Tested and working on **Windows ↔ Windows**, **Windows ↔ CachyOS/Arch**, and **Windows ↔ macOS (Apple Silicon, host mode)**. Other OS combinations need testing — if you hit a bug or test on another distro, [open an issue](https://github.com/Zatch07/photon/issues) or send a PR.

<!-- TODO: Replace with a 10-15s GIF or screenshot of Photon connecting & streaming -->
<!-- ![Photon Demo](assets/demo.gif) -->

---

## Why Photon?

When people say *"Sunshine and Moonlight just work,"* they're usually on the same Wi-Fi, port-forwarding their router (most ISPs don't even give you a public IP), or running Tailscale/ZeroTier so both PCs act like they're in the same house. Even then, you still have to manually install Sunshine, configure Linux permissions, pick an encoder, fix Discord audio, and type pairing PINs.

Photon automates all of it: **swap a friend code once, hit connect, and play.** Between two cities in India, it runs around **26 ms with 0% packet loss** — often outperforming Parsec.

| Feature | Photon | Parsec | Vanilla Sunshine + Moonlight |
| :--- | :---: | :---: | :---: |
| **Linux Host Mode** | ✅ Native (Wayland/KMS) | ❌ No | ⚠️ Manual setup |
| **No Port-Forwarding / VPN** | ✅ Built-in P2P (iroh QUIC) | ✅ Yes | ❌ Needs router / Tailscale |
| **No Accounts Required** | ✅ Friend Codes only | ❌ Account required | ✅ Local only |
| **Zero Pairing PINs** | ✅ Auto-paired | ✅ Yes | ❌ Manual PIN |
| **Multi-Friend Co-op** | ✅ Yes | ✅ Yes | ❌ Single client |
| **Open Source** | ✅ Yes | ❌ Proprietary | ✅ Yes |

---

## Features

* **Friends-Only P2P:** Only people you add via Friend Code can connect. Direct PC-to-PC hole-punching with automatic relay fallback.
* **Zero Pairing PINs:** Auto-pairs Sunshine and Moonlight behind the scenes with isolated per-friend profiles.
* **Host-Controlled Quality:** Set resolution, FPS, and bitrate globally or per friend.
* **Codec & Mouse Modes:** Pick `Auto`, `AV1`, `HEVC`, or `H.264` on the client, and toggle between `Desktop` (visible cursor) and `Game` (FPS look) mouse modes.
* **Multi-Friend Co-op:** Multiple friends can join one host simultaneously with player badges (`P1`, `P2`, ...) and a live input check.
* **Granular Input Controls:** Toggle controller, mouse, and keyboard access per session, switch between Xbox 360 and DS4 emulation, or enable **Trusted Auto-Accept** for close friends.
* **Discord-Friendly Audio:** On Linux, exclude apps like Discord from the stream while still hearing them locally. On Windows, Discord stays unmuted locally so you never lose voice chat.
* **Quality-of-Life:** System tray, Start on Login, clickable notifications, quick chat & clipboard share, friend nicknames, live ping, built-in logs tab, and one-click updates.

---

## Install

Download the latest release for your OS from [**GitHub Releases**](https://github.com/Zatch07/photon/releases). On first launch, Photon checks for Sunshine, Moonlight, and gamepad drivers and guides you through anything missing.

* **Windows (10/11):** Run `Photon_*_x64-setup.exe` (or `.msi`). If official Sunshine is already running as a service, click **Stop Background Sunshine** when prompted.
* **Arch / CachyOS:**
  ```bash
  sudo pacman -U photon-bin-*.pkg.tar.zst
  ```
  Leave capture/encoder on `Smart Auto` and click **Grant in Terminal** if prompted for KMS permissions.
* **Ubuntu / Debian:**
  ```bash
  sudo apt install ./Photon_*_amd64.deb
  ```
  *(Requires native Sunshine/Moonlight for now.)*
* **macOS (Apple Silicon):** Follow the step-by-step guide below.

### macOS Setup Guide (Easy Steps)

1. **Install Photon**
   Open `Photon_*_aarch64.dmg` and drag **Photon** into **Applications**.
   *(If Finder won't let you drag it, open **Terminal** while the `.dmg` is mounted and run:)*
   ```bash
   cp -R "/Volumes/Photon/Photon.app" /Applications/
   ```
2. **Clear the "damaged" warning (one time per install)**
   Because Photon isn't Apple-notarized yet, Chrome/Safari flags it. Open **Terminal** and run:
   ```bash
   xattr -cr /Applications/Photon.app
   ```
   *(If macOS still complains about the signature, also run `codesign --force --deep --sign - /Applications/Photon.app`.)*
3. **Install Sunshine & Moonlight**
   Launch **Photon** from Applications. When prompted, click **Install** (uses Homebrew: `sunshine` and `moonlight`).
4. **Grant Permissions (required for Hosting)**
   Open **System Settings → Privacy & Security**:
   * **Screen & System Audio Recording** *(or **Screen Recording**)*: click **`+`** and add `/Applications/Photon.app` **and** `/opt/homebrew/bin/sunshine` (press `Cmd + Shift + G` to paste the path). Toggle both **ON**.
   * **Device Control and Data Access** *(on macOS 27.2.1; called **Accessibility** on macOS 26 and earlier, or **System & App Protection Override** on 27.3+)*: add both `/Applications/Photon.app` and `/opt/homebrew/bin/sunshine` and toggle both **ON**.
   * **Quit Photon completely (`Cmd + Q`)** and reopen it so macOS applies the changes.
5. ***(Optional)* Mute Discord for the stream using BlackHole 2ch**
   By default Photon uses macOS's **Normal** system audio channel (captures everything). To keep Discord out of the stream while still hearing your friends:
   * Install **BlackHole 2ch** via Photon's prompt (or `brew install blackhole-2ch`).
   * Open **Audio MIDI Setup** → click **`+`** → **Create Multi-Output Device** → check your **Headphones** first, then **BlackHole 2ch** (turn on *Drift Correction* for BlackHole 2ch).
   * Set **System Settings → Sound → Output** to that **Multi-Output Device**.
   * In **Discord → Voice & Video → Output Device**, pick your **real headphones** (not `Default`, not Multi-Output, not BlackHole 2ch).
   * In Photon (**Settings → App Audio Muting** or the session request popup), switch **Host Audio Channel** to **BlackHole 2ch**, and allow **Microphone** permission once when asked.

> **Updating on macOS:** Because builds aren't signed with a paid Apple Developer account yet, macOS resets permissions whenever you overwrite `Photon.app`. After updating, go back to Step 4, remove the old **Photon** entries with **`−`**, add the new `/Applications/Photon.app` with **`+`**, and restart Photon (`Cmd + Q`).

---

## How to Connect

1. Swap **Friend Codes** in the **Friends** tab.
2. One person switches to **Host**.
3. The other switches to **Client** and clicks **Request Session**.
4. Host accepts (or enables **Trusted Auto-Accept**). Done.

---

## Known Bugs & Limitations

<details>
<summary><strong>Click to view current beta limitations (v0.4.16)</strong></summary>

* **macOS (Host & Client):** Hosting works from Apple Silicon Macs (tested with Windows client, `hevc_videotoolbox`, direct P2P). Not Apple-notarized yet (see the macOS setup guide above for `xattr` and permissions), virtual gamepads aren't available on stock Homebrew Sunshine, and BlackHole 2ch stream isolation requires the one-time Multi-Output Device setup. macOS Client mode still needs testing.
* **Linux ↔ Linux & Ubuntu/Debian:** Only Windows ↔ Windows and Windows ↔ CachyOS/Arch have been thoroughly tested.
* **Flatpak Sunshine/Moonlight:** Detected, but not auto-launched yet.
* **Dual-GPU Linux laptops:** May need manual capture testing if you have both an iGPU and dGPU.
* **Large co-op sessions (3–4+ players):** Needs more stress testing. Windows Xbox 360 emulation caps at 4 controllers (use DS4 mode on Windows or Linux for more). Player badges follow join order, not guaranteed controller slot order.
* **Windows stream-only Discord mute:** Not yet supported natively — use a virtual audio cable (VB-Cable / Sonar / VoiceMeeter) if needed.
* **Linux Discord echo:** When excluding an app on Linux, select your actual headphones in Discord/Vesktop instead of `Default`.
* **Strict NATs:** If direct hole-punching fails, traffic falls back to free overseas relays (higher ping, lower bitrate). You can configure a custom relay URL in **Settings**.
* **Brief network dips:** Short uplink hiccups can briefly drop video quality before recovering.
* **Distribution:** No signed auto-updates, AUR, `winget`, or Homebrew packages yet — download from Releases for now.

Found something broken? [Open an issue](https://github.com/Zatch07/photon/issues) with your OS, GPU, and the output from the **Logs** tab.

</details>

---

## Technical Details

Photon is a **Rust + Tauri v2** desktop app that glues together proven open-source tools instead of reinventing them:

* **Transport:** Wraps Sunshine traffic inside an [iroh](https://github.com/n0-computer/iroh) QUIC tunnel with **BBR3** congestion control. Uses UDP hole-punching for direct PC-to-PC paths and falls back to `presets::N0` relays (or a custom `iroh-relay` URL) only when direct fails.
* **Security:** Connections are TLS 1.3 encrypted and authenticated by cryptographic `EndpointId`. Non-friends are rejected. Sunshine binds strictly to `127.0.0.1` with UPnP disabled, and the frontend cannot run arbitrary shell commands.
* **Auto-Pairing:** Manages [Sunshine](https://github.com/LizardByte/Sunshine) on the host and [Moonlight](https://github.com/moonlight-stream/moonlight-qt) on the client with isolated per-friend profiles, skipping repeat pairing after the first connect. The host sends quality settings in the session accept message.
* **Linux Capture & Audio:** `Smart Auto` selects `kms` (requires `cap_sys_admin+p`) and `vaapi` on AMD/Intel GPUs to avoid Wayland portal freezes. Stream-only app exclusion creates a temporary PipeWire `photon_capture` sink + loopback with `--audio-on-host` so the host keeps listening locally.
* **Updates:** Downloads release artifacts from GitHub; on Linux it installs via `pkexec` (`pacman -U` / `apt install`) and relaunches. Ed25519 signature verification is planned.

---

## Build from Source

Requires **Rust >= 1.92**, **Node >= 20**, and standard Tauri v2 OS dependencies. Place real or stub binaries in `src-tauri/binaries/`.

```sh
npm install
npm run tauri dev
cargo test --offline --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

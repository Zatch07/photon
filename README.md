# Photon

A lightweight, friends-only P2P game streaming app (Parsec alternative) built with Rust, Tauri, [iroh](https://github.com/n0-computer/iroh), [Sunshine](https://github.com/LizardByte/Sunshine), and [Moonlight](https://github.com/moonlight-stream/moonlight-qt).

No accounts, no port-forwarding, no Tailscale, no random PCs on your network.

**Beta (`v0.4.14`).** Works well for Windows ↔ Windows and Windows ↔ CachyOS/Arch. Other setups still need testing. If you hit a bug or test on another OS, [open an issue](https://github.com/Zatch07/photon/issues) or send a PR.

---

## Why I built this

When people say "Sunshine and Moonlight just work," they're usually doing one of three things: playing on the same home Wi-Fi, port-forwarding their router (which only works if your ISP gives you a public IP — most don't), or putting Tailscale / ZeroTier underneath so both PCs act like they're in the same house. And almost all of them still had to manually install Sunshine, set KMS permissions on Linux, pick the encoder, fix Discord audio, and type a pairing PIN — they just only talk about the fun part once it's done.

With Photon, I'm trying to do the harder version: no port-forwarding, no Tailscale account, no manual pairing PIN, no manual Sunshine config, working on both Windows and CachyOS. It wraps Sunshine's real-time video packets inside an `iroh` QUIC tunnel (using direct UDP hole-punching, with free relays only as fallback). Normal raw UDP is forgiving on home Wi-Fi; pushing 30–60 FPS video through an encrypted tunnel across two different ISPs is where things get fragile.

The goal is one-click streaming to friends or your own PCs with minimal latency. Between two cities in India (Barmer ↔ Jaipur), it runs around **26 ms direct UDP with 0% packet loss** — sometimes better than Parsec.

---

## What works right now

- **Direct P2P over `iroh` (QUIC + BBR3):** Friends-only whitelist using cryptographic `EndpointId`s. No port-forwarding. Optional custom `iroh-relay` URL in Settings if your ISP has terrible NAT.
- **No manual pairing:** Photon auto-pairs Sunshine and Moonlight behind the scenes with isolated per-friend profiles, so repeat connects skip pairing.
- **Host-controlled quality:** Host picks resolution (`720p`/`1080p`/`1440p`), FPS (`30`/`60`/`120`), and bitrate — either globally, via **Quick Host Quality** on the Dashboard, or per friend under **Friends → Stream Quality**.
- **Video codec picker:** `Auto`, `AV1`, `HEVC`, or `H.264` on the Client (tested on RTX 4070 SUPER ↔ RX 7800 XT).
- **Mouse mode toggle:** `Desktop` (visible cursor, good for desktops and VMs) or `Game` (relative FPS look).
- **Smart Auto on Linux:** Picks `kms` on real GPUs with `cap_sys_admin` and `vaapi` on AMD/Intel GPUs (fixes the Hyprland black screen and freeze issues). Prompts you to run **Grant in Terminal** if `cap_sys_admin` is missing.
- **Multi-friend co-op:** Multiple friends can connect to one Host at the same time (unlimited by default, optional cap in Settings) with `P1` / `P2` / `P3` slot badges and live per-player input check.
- **Host input controls:** Gamepad (`Auto` / `Xbox 360` / `DS4`), Mouse, and Keyboard toggles — plus mid-session toggling (reloads Sunshine in ~2–3s) and Trusted Auto-Accept for friends you trust.
- **Audio:**
  - **Linux (PipeWire):** True stream-only exclusion via a temporary `photon_capture` sink + loopback, so you keep hearing Discord and friends only hear the game.
  - **Windows:** Leaves Discord unmuted locally so you never lose voice chat while hosting.
- **Everyday stuff:** System tray (or quit on close), Start on Login, focus-aware clickable desktop notifications, quick encrypted chat/clipboard share, custom friend nicknames, live ping & Direct/Relay badge, logs tab, missing-dependency warnings, and background `SunshineService` conflict detection on Windows.
- **One-click updates:** Downloads from GitHub Releases and installs automatically (uses `pkexec` on Arch/CachyOS/Debian/Ubuntu with auto-relaunch).

---

## Known bugs & what hasn't been tested yet

This is a beta, not a finished 1.0. Some things haven't been tested on real hardware yet:

- **macOS (Host & Client):** `.dmg` builds in CI, hasn't been tested on an actual Mac. Not Apple-notarized yet.
- **Linux ↔ Linux:** Only Windows ↔ Windows and Windows ↔ CachyOS have been tested properly.
- **Ubuntu / Debian:** `.deb` and `.AppImage` builds haven't been tested live yet (including the `pkexec` auto-updater).
- **Flatpak Sunshine/Moonlight:** Detection works, automatic `flatpak run` launching isn't wired up yet.
- **Dual-GPU laptops/desktops on Linux:** KMS can occasionally need manual testing if there's an iGPU + dGPU combo.
- **3–4+ player controller stress testing:** Windows XInput caps Xbox 360 pads at 4 (use DS4 mode or Linux `uinput` for more). Player badges (`P1`, `P2`, ...) follow join order, not guaranteed XInput order if you already have a controller plugged in.
- **Windows stream-only Discord muting:** Sunshine captures the whole Windows audio device, so you can't mute *only* Discord for the stream without muting it for yourself too. If you want that on Windows, use a virtual cable (VB-Cable / Sonar / VoiceMeeter).
- **Linux Discord echo:** If you turn on PipeWire audio exclusion, pick your actual headphones inside Discord/Vesktop's output settings instead of `Default`.
- **Relay fallback:** If UDP hole-punching fails between two strict NATs, traffic goes through free overseas `presets::N0` relays (higher ping, lower bitrate). Hosting a closer `iroh-relay` fixes that.
- **Brief uplink hiccups:** Can briefly dip framerate/bitrate before BBR3 recovers.
- **No signed auto-updates yet:** Checks GitHub release URLs; Ed25519 signing isn't set up yet.
- **No AUR / `winget` / Homebrew packages yet:** Download from Releases for now.

Found something broken? [Open an issue](https://github.com/Zatch07/photon/issues) with your OS, GPU, and the lines from the **Logs** tab (`Tunnel path selected`, `Tunnel stats`, and any Sunshine/Moonlight errors). PRs are welcome.

---

## Install

Grab the file for your OS from [Releases](https://github.com/Zatch07/photon/releases). On first launch Photon checks for Sunshine, Moonlight, and gamepad drivers and walks you through installing anything missing.

**Windows (10/11)**
Run `Photon_*_x64-setup.exe` (or `.msi`). If official Sunshine is already running as a background service, Photon shows a **Stop Background Sunshine** button — or run in Admin PowerShell:
```powershell
Stop-Service SunshineService -Force
Set-Service SunshineService -StartupType Manual
```

**Arch / CachyOS**
```sh
sudo pacman -U photon-bin-*.pkg.tar.zst
```
Leave **Linux Capture Backend** and **Host Video Encoder** on `Smart Auto`, and click **Grant in Terminal** when Photon asks for KMS permissions (`cap_sys_admin`).

**Ubuntu / Debian**
```sh
sudo apt install ./Photon_*_amd64.deb
```
Native Sunshine/Moonlight packages are currently required (Flatpak launching isn't wired up yet).

**macOS (Apple Silicon — untested)**
Open `Photon_*_aarch64.dmg` and drag Photon into Applications. Install Sunshine and Moonlight via Homebrew if prompted.

---

## How to connect

1. Copy your Friend Code from the top bar and swap codes in **Friends**.
2. One person switches to **Host** (and sets quality if they want).
3. The other switches to **Client**, picks a codec/mouse mode if they want, and clicks **Request Session**.
4. Host accepts (or enables **Trusted Auto-Accept** in Friends). Stream starts automatically.

---

## Build from source

Requires Rust >= 1.92, Node >= 20, and standard Tauri v2 OS deps (MSVC Build Tools on Windows; `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `libssl-dev`, `libgtk-3-dev` on Linux). Put real or stub binaries in `src-tauri/binaries/`.

```sh
npm install
npm run tauri dev
cargo test --offline --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

---

## Security notes

All peer connections are end-to-end encrypted with `iroh` QUIC (TLS 1.3 authenticated by `EndpointId`). Non-friends are rejected. Sunshine binds only to `127.0.0.1` with UPnP disabled, and the frontend can't run arbitrary shell commands.

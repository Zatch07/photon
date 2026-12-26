# Photon

A lightweight, friends-only P2P game streaming app (like Parsec) for Windows and Linux.

No accounts, no port-forwarding, no Tailscale, no random PCs on your network.

**Beta (`v0.4.14`).** Works well for Windows ↔ Windows and Windows ↔ CachyOS/Arch. Other setups still need testing. Hit a bug or tested on another OS? [Open an issue](https://github.com/Zatch07/photon/issues) or send a PR.

---

## Why I built this

When people say "Sunshine and Moonlight just work," they're usually on the same home Wi-Fi, port-forwarding their router (most ISPs don't even give you a public IP), or running Tailscale / ZeroTier so both PCs act like they're in the same house. And almost all of them still had to manually install Sunshine, set Linux permissions, pick an encoder, fix Discord audio, and type a pairing PIN.

Photon handles that for you: swap a friend code once, hit connect, and play. Between two cities in India (Barmer ↔ Jaipur), it runs around **26 ms with 0% packet loss** — sometimes better than Parsec.

---

## What works

- **Friends-only connections:** Only people you add can connect. No port-forwarding or VPN setup.
- **No pairing PINs:** Connects straight to your friend's PC automatically.
- **Host controls quality:** Host picks resolution, FPS, and bitrate (globally or per friend).
- **Codec & mouse options:** Pick `Auto`, `AV1`, `HEVC`, or `H.264` on the client, and switch between `Desktop` (visible cursor) and `Game` (FPS look) mouse modes.
- **Multi-friend co-op:** Multiple friends can join one host at once, with player badges (`P1`, `P2`, ...) and a live input check.
- **Input controls:** Toggle controller, mouse, and keyboard access per session, choose Xbox 360 or DS4 emulation, or turn on Trusted Auto-Accept for close friends.
- **Discord-friendly audio:** On Linux you can mute apps like Discord for the stream while still hearing them yourself. On Windows, Discord stays unmuted locally so you don't lose voice chat.
- **Small quality-of-life stuff:** System tray, Start on Login, clickable notifications, quick chat/clipboard share, friend nicknames, live ping, logs tab, and one-click updates.

---

## Known bugs & untested stuff

Still a beta, not a 1.0 yet:

- **macOS (Host & Client):** Builds in CI, not tested on a real Mac or Apple-notarized yet.
- **Linux ↔ Linux & Ubuntu/Debian:** Only Windows ↔ Windows and Windows ↔ CachyOS have been tested properly.
- **Flatpak Sunshine/Moonlight:** Detected, not auto-launched yet.
- **Dual-GPU Linux laptops:** May need manual capture testing if you have both an iGPU and dGPU.
- **Large co-op sessions (3–4+ players):** Still needs stress testing. Windows Xbox 360 emulation caps at 4 controllers (use DS4 mode on Windows or Linux for more). Player badges follow join order, not guaranteed controller slot order.
- **Windows stream-only Discord mute:** You can't mute *only* Discord for the stream on Windows yet — use a virtual cable (VB-Cable / Sonar / VoiceMeeter) if you need that.
- **Linux Discord echo:** When excluding an app on Linux, pick your actual headphones in Discord/Vesktop instead of `Default`.
- **Strict NATs:** If a direct connection fails, traffic falls back to free overseas relays (higher ping, lower bitrate). You can set your own relay URL in Settings.
- **Brief network dips:** Short uplink hiccups can briefly drop quality before it recovers.
- **Distribution:** No signed auto-updates, AUR, `winget`, or Homebrew packages yet — download from Releases for now.

Found something broken? [Open an issue](https://github.com/Zatch07/photon/issues) with your OS, GPU, and the lines from the **Logs** tab. PRs are welcome.

---

## Install

Grab the file for your OS from [Releases](https://github.com/Zatch07/photon/releases). On first launch Photon checks for Sunshine, Moonlight, and gamepad drivers and guides you through anything missing.

- **Windows (10/11):** Run `Photon_*_x64-setup.exe` (or `.msi`). If official Sunshine is already running as a service, click **Stop Background Sunshine** when prompted.
- **Arch / CachyOS:** `sudo pacman -U photon-bin-*.pkg.tar.zst`. Leave capture/encoder on `Smart Auto` and click **Grant in Terminal** if asked for KMS permissions.
- **Ubuntu / Debian:** `sudo apt install ./Photon_*_amd64.deb` (native Sunshine/Moonlight required for now).
- **macOS (Apple Silicon, untested):** Open `Photon_*_aarch64.dmg` and install Sunshine/Moonlight via Homebrew if prompted.

---

## How to connect

1. Swap Friend Codes in **Friends**.
2. One person switches to **Host**.
3. The other switches to **Client** and clicks **Request Session**.
4. Host accepts (or enables **Trusted Auto-Accept**). Done.

---

## Technical details

Under the hood, Photon is a Rust + Tauri v2 desktop app that glues together existing open-source tools instead of reinventing them:

- **Transport:** Wraps Sunshine's traffic inside an [iroh](https://github.com/n0-computer/iroh) QUIC tunnel with **BBR3** congestion control. Uses UDP hole-punching for direct PC-to-PC paths and falls back to `presets::N0` relays (or a custom `iroh-relay` URL) only when direct fails.
- **Security:** Connections are TLS 1.3 encrypted and authenticated by cryptographic `EndpointId`. Non-friends are rejected. Sunshine binds strictly to `127.0.0.1` with UPnP disabled, and the frontend can't run arbitrary shell commands.
- **Auto-pairing:** Photon runs [Sunshine](https://github.com/LizardByte/Sunshine) on the host and [Moonlight](https://github.com/moonlight-stream/moonlight-qt) on the client with isolated per-friend profiles, skipping repeat pairing after the first connect. The host sends its quality settings in the session accept message.
- **Linux capture & audio:** `Smart Auto` picks `kms` (requires `cap_sys_admin+p`) and `vaapi` on AMD/Intel GPUs to avoid Wayland portal freezes. Stream-only app exclusion uses a temporary PipeWire `photon_capture` sink + loopback with `--audio-on-host` so the host keeps listening locally.
- **Updates:** Downloads release artifacts from GitHub; on Linux it installs via `pkexec` (`pacman -U` / `apt install`) and relaunches. Ed25519 signing isn't wired up yet.

### Build from source

Requires Rust >= 1.92, Node >= 20, and standard Tauri v2 OS deps. Place real or stub binaries in `src-tauri/binaries/`.

```sh
npm install
npm run tauri dev
cargo test --offline --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

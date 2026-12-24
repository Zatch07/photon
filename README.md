# Photon

Lightweight, low-CPU desktop P2P game streaming app built with **Rust**, **Tauri v2**, **iroh v1.7.0**, **Sunshine**, and **Moonlight**.

## Build Status

- [x] **Phase 1:** Tauri v2 scaffold, Rust module layout, SQLite persistence (`identity`, `settings`, `friends`, `friend_requests`, `excluded_audio_apps`), `externalBin` sidecar configuration, and 3-page UI shell (**Dashboard**, **Friends**, **Settings**). *(tag: `phase-1`)*
- [x] **Phase 2:** Persistent `iroh::Endpoint` (`presets::N0` + optional custom relay override), `/stream-app/control/1` router with strict whitelist + sender verification, `FriendRequest` / `FriendAccept` flow, native notifications, and live Online/Offline presence pinging. *(tag: `phase-2`)*
- [x] **Phase 3:** Native notification + Host `SessionRequest` approval modal (Gamepad/Mouse/Keyboard toggles), `SessionEnd` teardown, and `/stream-app/tunnel/1` QUIC bidirectional TCP stream (`47984`, `47989`, `48010`) + unreliable UDP datagram (`47998`–`48000`, `48002`, `48010`) local port forwarder. *(tag: `phase-3`)*
- [x] **Phase 4:** `sunshine` & `moonlight` sidecar orchestration, localhost config generation, automated `/api/pin` pairing via Sunshine's local HTTPS API, and Linux PipeWire per-app audio exclusion (`pw-dump` + `pactl` `photon_capture` virtual sink). *(tag: `phase-4`)*

## Prerequisites (Target Dev Machine)

- Rust toolchain >= 1.92 (required by `iroh 1.7.0` and `tauri 2.13`)
- Node.js >= 20 (for `@tauri-apps/cli`)
- On Linux: Tauri v2 WebKitGTK/GTK system libraries + `pipewire` (`pw-dump`)
- Sidecar binaries placed in `src-tauri/binaries/` (see [src-tauri/binaries/README.md](src-tauri/binaries/README.md))

## Quick Start

```sh
npm install
npm run tauri dev
```

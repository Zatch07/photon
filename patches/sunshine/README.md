# Windows WASAPI Process Loopback Patch for Sunshine

Adds `excluded_audio_pid` to Sunshine's Windows audio backend (`src/platform/windows/audio.cpp`) using Microsoft's `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK` API (`PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`).

- **Zero virtual audio drivers** (works like Parsec on Windows 10 2004+ / Windows 11).
- **Windows only** — Linux and macOS are untouched.
- **Safe fallback** — if `excluded_audio_pid` is `0` or Process Loopback fails to initialize, Sunshine falls back to normal WASAPI loopback automatically.
- **One root app tree at a time** — Photon walks parent PIDs to pass the top-level PID (e.g. root `Discord.exe`), so all child/helper processes are excluded together.

## How to build the patched Windows Sunshine zip (once in the cloud)

1. Fork [LizardByte/Sunshine](https://github.com/LizardByte/Sunshine) on GitHub.
2. Apply the patch on your fork:
   ```sh
   git clone https://github.com/<you>/Sunshine.git
   cd Sunshine
   git apply ../Photon/patches/sunshine/windows-process-loopback.patch
   git commit -am "feat(windows): add excluded_audio_pid WASAPI process loopback"
   git push
   ```
3. Run the fork's existing Windows GitHub Actions build workflow (no local C++ toolchain needed).
4. Grab the built Windows portable zip (`sunshine-windows-amd64-portable.zip`) from the Actions artifact / release and use it as Photon's bundled Windows Sunshine binary.

You only need to rebuild this fork when you choose to update Sunshine itself.

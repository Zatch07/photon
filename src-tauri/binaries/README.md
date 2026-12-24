# Sidecar Binaries

Tauri v2 requires `externalBin` sidecar executables to be suffixed with the Rust target triple of the build machine.

Place the compiled binaries here before running `tauri build` (or `tauri dev` when testing Phase 4):

- **Linux (x86_64):**
  - `sunshine-x86_64-unknown-linux-gnu`
  - `moonlight-x86_64-unknown-linux-gnu`
- **Linux (aarch64):**
  - `sunshine-aarch64-unknown-linux-gnu`
  - `moonlight-aarch64-unknown-linux-gnu`
- **Windows (x86_64, dev only):**
  - `sunshine-x86_64-pc-windows-msvc.exe`
  - `moonlight-x86_64-pc-windows-msvc.exe`

You can discover your exact target triple with:

```sh
rustc -Vv | grep host
```

Make sure Linux binaries have executable permissions (`chmod +x`).

# Starter Draft: `Dioxus 0.7/0.8` (`Subsecond` + `Blitz`) vs. `Tauri 2` for `id` and `Launchpad`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)

## Goal

Compare **Dioxus `0.7.12` / `0.8-alpha`** (`Subsecond` hot-patching, `WASM-Split`, `Blitz` WGPU native, built-in Android 16 KB alignment) against **Tauri 2** for `id` (rich ProseMirror editor) and `Launchpad` / `Super` companion apps.

## Open Questions for `r2`

1. Can we adopt `Subsecond` standalone via `dx serve` for Rust dev-loop hot-patching in `Launchpad` or `Roc Arcade` hosts without changing UI frameworks?
2. How does `Dioxus 0.8` `WASM-Split` + WebView Android APK size compare against `Tauri 2` Android builds?
3. What CSS/IME/accessibility gaps still block `Blitz 0.3` for rich-text editing?

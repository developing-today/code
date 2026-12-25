# Starter Draft: `Slint 1.18` (`WGPU 30` / `Vello` / `LinuxKMS`) vs. `Dioxus 0.8` for Embedded & Kiosk UIs

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
  - [android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)

## Goal

Compare **Slint `1.18`** (`FemtoVGWGPURenderer` / `Vello` / `LinuxKMS` / `no_std` software renderer) against **Dioxus `0.8`** (`Blitz`) for zero-WebView arcade cabinet frontends, homelab rack status displays, and WGPU-embedded HUDs.

## Open Questions for `r2`

1. What is the compressed `.wasm` size of a minimal Slint `1.18` dashboard now that browser image decoding and font subsetting landed?
2. How does `FemtoVGWGPURenderer` integrate into a custom `wgpu` / `SDL3` `ROC Arcade` host loop?
3. Does Slint's GPLv3 / Royalty-Free license cleanly cover our open-source `developing-today/code` tools?

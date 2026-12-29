# Wasm-First PWA Cartridge Delivery from RepsiMan for ROC Arcade (Starter Draft)

- **Slug**: `wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter`
- **Category**: ROC Arcade Distribution & Wasm PWA
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [PSXRecomp, WebAssembly-First Static Recompilation (RepsiMan) & PS2Recomp (2026)](./psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Adopt `RepsiMan`'s browser/PWA-first distribution model for ROC Arcade:

1. Package each cartridge as a zero-install offline-capable PWA (Wasm32 + service-worker cache + IndexedDB persistent saves).
2. Keep optional QoL shell overlays (widescreen, save slots, frame-pacing HUD) strictly decoupled from pure Roc cartridge logic.

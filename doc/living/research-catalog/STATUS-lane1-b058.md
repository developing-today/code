# Research Library Status Tracker — Lane 1 Batch `b058`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b058`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed & Refreshed in `lane1-b058`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026` | Rust Game Engines, ECS Architecture, WebGPU & Rollback Netcode | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter`, `bevy-017-and-018-sep-2025-to-jan-2026-solari-raytracing-feathers-headless-ui-subsecond-hotpatching-and-automatic-gamepad-nav-2026`, `ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026` | `Refs #20785`, `Refs #28437` | Bevy `0.19` (Jun 19, 2026) ships `bsn!`, Resources-as-Components, Render-Graph-as-Systems, headless `bevy_gltf`, GPU light clustering (~20x), Contact Shadows, graduated Feathers, `EditableText`, App Settings, and `bevy_ggrs 0.22.0` (`bevy ^0.19`, `ggrs ^0.13.0`) | External `.bsn` asset hot-reload timeline; Wasm binary size after `0.19` audio decoupling |
| `tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026` | Fantasy Consoles, WebAssembly Cartridge Runtimes & WebGPU Delivery | `games-and-engines` | `r2` | `2026-12-24` | `2027-06-24` | `tic-80-141-ram-pcm-webgpu-fallback-and-pwa-icons-for-roc-arcade-starter`, `tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026`, `tic-80-cart-png-chunk-and-playdate-1bit-design-for-roc-arcade` | `Refs #20785`, `Refs #28437` | TIC-80 `v1.2`–`v1.4.1` adds zero-toggle WebGPU/WebGL player switching, sokol web layer + 4 MiB Wasm stack check, native Metal, 128-sample/frame 7680 Hz RAM-poked PCM, Zig 0.17 & TinyGo templates, per-game iOS PWA cover icons, and drops pForth | ROC Arcade Wasm PCM ring sample rate vs. byte budget; sokol vs. wgpu WebGPU bundle size |
| `jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026` | FPGA Arcade Preservation, Hardware Verification & Catalog Governance | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `jotego-jtsim-scene-regression-and-rom-free-distribution-for-roc-arcade-starter`, `jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026`, `jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade` | `Refs #20785`, `Refs #28437` | `jtcores` reached 1,250+ titles (Sep 2026) using source-generated `jtbin/game_list`, `jtbindb.json.zip` downloader index, `jtsim -s <scene>` regression fixtures, shared `JTKICAD` PCB schematics, reusable YM2612/YM2203/YM2151 RTL, and strict ROM-free distribution | Automated visual-diff thresholds for ROC Arcade `ver/<scene>` CI runs |

## Starter Drafts Added in `lane1-b058`

- `bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `tic-80-141-ram-pcm-webgpu-fallback-and-pwa-icons-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `jotego-jtsim-scene-regression-and-rom-free-distribution-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane1-b059+`

- `mister-pi-and-superstation-one-2026-fpga-hardware-cost-curve` (MiSTer Pi & Taki Udon SuperStation One FPGA hardware availability & open-source core parity)
- `godot-45-to-46-webgpu-jolt-and-c-sharp-wasm-2026` (Godot 4.5–4.6 Jolt Physics default, WebGPU renderer & Android 16KB page compliance)
- `firefly-zero-rust-zig-wasm-handheld-sdk-2026` (Firefly Zero multiplayer Wasm handheld ABI, `wasmi` footprint & ROC Arcade cartridge portability)
- `love2d-12-sdl3-and-web-export-for-2d-arcade-2026` (LÖVE 12 SDL3 migration, LuaJIT/Wasm web builds & 2D shader pipeline)

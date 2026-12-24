# Research Library Status Tracker — Lane 1 Batch `b059`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b059`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed & Refreshed in `lane1-b059`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026` | FPGA Retro Hardware, MiSTer Ecosystem & Arcade Display Preservation | `games-and-engines` | `r2` | `2026-12-24` | `2027-06-24` | `superstation-one-and-mister-pi-cabinet-target-for-roc-arcade-starter`, `jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026`, `mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026` | `Refs #20785`, `Refs #28437` | Retro Remake SuperStation One (\$249 Batch 5: Cyclone V, 128 MB SDRAM, 24-bit DAC, simultaneous HDMI 1536p/1440p + analog CRT, dual PS1 SNAC, SuperDock) & MiSTer Pi (\$150 base + \$10 NFC pack) cut MiSTer FPGA entry cost while staying open-source and ROM-free | SuperDock optical drive latency & batch availability; next-gen non-Cyclone V FPGA roadmap |
| `box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026` | Deterministic Physics Engines, C17/FFI Extensions & Godot 4.6–4.7 Packaging | `games-and-engines` | `r2` | `2026-12-24` | `2027-06-24` | `box3d-c17-deterministic-physics-and-replay-for-roc-arcade-starter`, `godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026`, `godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh` | `Refs #20785`, `Refs #28437` | `box3d-godot` packages a portable C17 multithreaded/SIMD cross-platform deterministic 3D physics + replay engine as one 5-platform GDExtension zip for Godot `>= 4.6` (`4.7` demo), highlighting `template_debug` vs. `template_release` export pitfalls alongside Godot `4.6`'s Jolt/AccessKit/LibGodot MIT baseline | Box3D Wasm SIMD determinism benchmark vs. Rapier `enhanced-determinism` |
| `love-12-sdl3-3410-migration-megasource-cmake-and-linux-packaging-2026` | 2D Arcade Frameworks, SDL3 Adoption & Cross-Platform Native Packaging | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `love-12-sdl3-megasource-and-nix-packaging-for-roc-arcade-starter`, `love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026`, `sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026` | `Refs #20785`, `Refs #28437` | LÖVE 12 migrates fully to SDL3 (`megasource` updated to `3.4.10`, VS 2019+/CMake) and recommends `love-appimage-source` on Linux because distros still lag on SDL3 packaging | LÖVE 12 final stable tag date & Emscripten/Wasm SDL3 web export status |

## Starter Drafts Added in `lane1-b059`

- `superstation-one-and-mister-pi-cabinet-target-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `box3d-c17-deterministic-physics-and-replay-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `love-12-sdl3-megasource-and-nix-packaging-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane1-b060+`

- `firefly-zero-zig-and-rust-wasm-handheld-sdk-2026` (Firefly Zero Zig/Rust Wasm32 handheld SDK, `wasmi` ESP32-S3 memory budget & multiplayer ABI)
- `mame-029x-late-2026-arcade-preservation-and-chd-v5-2026` (Late-2026 MAME 0.29x driver milestones, Lua plugins & CHD v5 preservation)
- `pico-8-advent-2026-and-picotron-03-beta-audio-and-bbs-2026` (Picotron `0.3.0d2` Beta Splore/BBS highscores & PICO-8 late-2026 cartridge ecosystem)
- `raylib-55-to-60-webgpu-and-sdl3-backend-for-arcade-2026` (Raylib 5.5–6.0 backend evolution, minimal C99 ABI & Wasm binary footprint)

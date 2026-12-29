# TIC-80 `1.2`–`1.4.1` (`b3dbd59`): Multi-Backend Matrix (Metal/Swift, Sokol Android, ESP-IDF Tanmatsu, Libretro), Polyglot VM Save-State Trade-Offs, and MIT `-DBUILD_PRO=On` Model for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b079`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, Android/Wasm/macOS hosts, Nix packaging
- **Related catalog notes**:
  - [TIC-80 `1.4.1`: WebGPU Player, Sokol Wasm, PCM Channel, and Zig `0.17` (2026)](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
  - [TIC-80 and Playdate: Constrained Fantasy and Handheld Arcade Contracts (2026)](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md)
  - [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds, and Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [PICO-8 `0.2.6`–`0.2.7` (2024–2026): `z8lua` Preprocessor Removal, Untrusted Cart Security Patch, P8SCII Outlines, and Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [Picotron `0.2`–`0.3` Beta (2026): Fantasy Workstation, POD Filesystem, PFX6416 Synth, 8 MIPS Lua 5.4, and 256K PNG Cartridges](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [Pyxel `2.5`–`3.0.8` (2025–2026): Rust Core, Cube 3D, Wasm SIMD128, Headless Mode, and MML](./pyxel-25-to-308-2025-2026-rust-core-cube-3d-wasm-simd128-headless-and-mml-2026.md)

## Executive Summary

Following nearly three years on `1.1.2837`, **TIC-80** accelerated rapidly through **`1.2.0` -> `1.3.0` -> `1.4.0` -> `1.4.1` (`b3dbd59`)** in 2026 ([`nesbox/TIC-80` Releases](https://github.com/nesbox/TIC-80/releases); [TIC-80 Learn Docs](https://tic80.com/learn)). Looking beyond its WebGPU player and RAM-backed PCM channel, four architectural patterns in TIC-80 `1.2`–`1.4.1` directly inform **ROC Arcade Catalog (`#28437`)**:

1. **Multi-Backend System Matrix**: TIC-80 maintains parallel platform backends inside one MIT CMake codebase — a **native Apple Metal / AppKit / AVFoundation / GameController / Swift** backend (macOS-only), **Sokol** (desktop, WebGL/WebGPU web player, and `build/android-sokol`), **SDL2** (`build/android`), **ESP-IDF (`src/system/tanmatsu`)** for embedded Tanmatsu/Konsool hardware, **devkitPro** (Nintendo 3DS/Switch), and **Libretro (`-DBUILD_LIBRETRO=On`)** ([`nesbox/TIC-80` README](https://github.com/nesbox/tic-80)).
2. **Polyglot VM Maintenance Burden & The Libretro Save-State Gap**: Supporting 12+ embedded scripting VMs (Lua 5.4, YueScript, Fennel 1.5.0, Janet, Squirrel, QuickJS, PocketPy 2.0.4, Ruby, Wren, MiniScript 2, Gravity added in `1.4.0` while Forth was dropped, plus WASM with a **4 MiB stack + overflow check** and Nim/TinyGo/Zig `0.17` templates) produces continuous per-VM leak/edge-case maintenance (Squirrel `TIC`/`BOOT` stack leaks, Python `sfx()`/`eval` bugs, JS empty `eval` crashes) — AND explains why the **[Libretro TIC-80 core](https://docs.libretro.com/library/tic80/) cannot support Save States (`✕`), Rewind (`✕`), or RetroArch Memory-Monitoring Achievements (`✕`)**, unlike pure-Wasm linear-memory consoles such as WASM-4.
3. **Launch-Provenance Pause Menu & `devmode` Removal (`1.2.0+`)**: Pause/ESC behavior now strictly follows **where the run started** (player launch opens the pause menu; studio/`Ctrl+R` returns to the editor), removing the `devmode` flag so cartridges cannot spoof host escape behavior ([`nesbox/TIC-80` Releases](https://github.com/nesbox/TIC-80/releases)).
4. **MIT + `-DBUILD_PRO=On` Open-Core Distribution**: TIC-80 ships under the **MIT License** (with vendored dependency tracking in `THIRD_PARTY_LICENSES.md`) while funding development through \$5 itch.io Pro binaries (8 memory banks, VCS-friendly text-project cartridges, editorless standalone export) that anyone can legitimately build from source via `cmake .. -DBUILD_PRO=On` ([`nesbox/TIC-80` README](https://github.com/nesbox/tic-80); [Lospec](https://lospec.com/software/tic-80)).

## 1. Architectural Comparison: Polyglot Embedded VMs (TIC-80) vs. Single Wasm Linear Memory (WASM-4 / ROC Arcade)

| Dimension                          | TIC-80 (`1.2`–`1.4.1`, MIT)                                                                                                                                                                                  | WASM-4 / ROC Arcade Wasm Host                                                                                                                                                     |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Guest Languages**                | 12+ embedded interpreters (Lua, JS, Python, Ruby, Squirrel, Wren, Fennel, Janet, YueScript, MiniScript, Gravity) + WASM (4 MiB stack).                                                                       | Any language compiling to Wasm32 (Roc, Rust, Zig, TinyGo, C) behind **one** deterministic host ABI.                                                                               |
| **Save States, Rewind & Rollback** | **Unsupported (`✕`)** in Libretro core because each native C/C++ VM carries opaque heap/stack state ([Libretro TIC-80 Docs, Oct 22, 2026](https://docs.libretro.com/library/tic80/)).                        | **Trivial**: snapshotting fixed linear Wasm memory + host registers unlocks deterministic save states, rewind, and GGPO-style rollback netplay for every cartridge automatically. |
| **Memory-Mapped Audio/Video**      | 96 KiB RAM (`peek`/`poke`/`memcpy`/`memset`), 240×136 16-color display, `BDR` scanline callbacks, plus 128-sample/frame 7680 Hz RAM PCM channel (`1.2.0+`) usable from any language with zero new API calls. | Fixed memory-mapped framebuffer/audio ring buffer lets every guest language share zero-boilerplate audio/video primitives.                                                        |
| **Host Escape & Sandboxing**       | `1.2.0+` binds ESC/menu behavior to launch provenance (not cartridge flags) and removes `devmode`.                                                                                                           | Host-enforced escape/menu overlay independent of guest cartridge state.                                                                                                           |

## 2. Concrete Relevance to ROC Arcade Catalog (`#28437`) & `developing-today/code`

1. **Stay Wasm-only for guest execution — do not embed native scripting VMs**: TIC-80's `1.2`–`1.4.1` changelog and Libretro save-state gap (`✕`) prove that embedding multiple native interpreters multiplies per-language bug surface and destroys universal save-states/rewind. Compile Roc/Rust/Zig/TinyGo cartridges to Wasm instead.
2. **Adopt TIC-80's launch-provenance ESC/pause contract**: Make ROC Arcade's pause/system menu strictly controlled by host launch mode (Player vs. Studio/Dev) so untrusted cartridges can never trap or spoof the system menu.
3. **Copy the RAM-mapped PCM ring buffer & 4 MiB Wasm stack check**: Exposing a small fixed PCM audio buffer in linear memory (`128 samples/frame` style) and enforcing an explicit Wasm stack-overflow check keep the ROC Arcade host ABI minimal and crash-safe across desktop, Android, and WebGPU/WebGL.

## References

1. [`nesbox/TIC-80` — Official Repository (MIT License, `-DBUILD_PRO=On`, Native Metal/Swift, Sokol Android, ESP-IDF Tanmatsu, Libretro)](https://github.com/nesbox/tic-80)
2. [`nesbox/TIC-80` Releases — `1.2.0` through `1.4.1` (Polyglot VMs, 4 MiB Wasm Stack Check, Launch-Provenance Pause Menu, `devmode` Removal, PCM RAM Channel)](https://github.com/nesbox/TIC-80/releases)
3. [TIC-80 Learn Documentation (`1.4.1 b3dbd59`, 96 KiB RAM, `BDR` Scanline, FFT/VQT & `ttri` APIs)](https://tic80.com/learn)
4. [Libretro Docs — _TIC-80 Core Feature Matrix_ (Oct 22, 2026: Saves/Netplay `✔`, Save States/Rewind/Achievements `✕`)](https://docs.libretro.com/library/tic80/)
5. [TIC-80 Community on itch.io — `1.2.0`, `1.3.0`, `1.4.0` Release Notes (Gravity Added, Forth Removed, WebGPU Player)](https://nesbox.itch.io/tic80/community)

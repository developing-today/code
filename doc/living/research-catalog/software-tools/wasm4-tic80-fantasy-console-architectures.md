# WASM-4 & TIC-80 Fantasy Consoles: Memory-Mapped ABIs & Roc/Wasm Portability

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Overview

Fantasy consoles intentionally impose tight hardware-like budgets (fixed linear memory, small indexed palettes, 4-channel chiptune audio, deterministic 60 Hz frame loops) to eliminate engine bloat and guarantee long-term cartridge portability. **WASM-4** and **TIC-80** represent two complementary open-source designs directly relevant to the **ROC Arcade Catalog (`#28437`)**: WASM-4 defines a minimal 64 KB WebAssembly-native memory-mapped ABI, while TIC-80 combines a full built-in creative suite with multi-language scripting—including WebAssembly—and native desktop, mobile, web, and libretro runtimes.

## Verified Architecture & Technical Comparison

| Dimension                        | WASM-4 ([Memory Layout](https://wasm4.org/docs/reference/memory/))                                                                              | TIC-80 ([nesbox/TIC-80](https://github.com/nesbox/tic-80))                                                                                   |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **Display & Palette**            | `160×160` px, 4-color 32-bit RGB `PALETTE`, 2 bits/pixel packed `FRAMEBUFFER` (6,400 bytes)                                                     | `240×136` px, 16-color palette (Sweetie-16 default), 256 `8×8` sprites + tilemap                                                             |
| **Memory Model**                 | Fixed **64 KB** little-endian WebAssembly linear memory with memory-mapped I/O registers                                                        | 272 KB total RAM (240 KB + 32 KB VRAM), up to 8 swappable memory banks in PRO (buildable via `-DBUILD_PRO=On`)                               |
| **Input & Netplay Registers**    | `GAMEPADS` (4 × 1 byte), `MOUSE_X`/`MOUSE_Y` (i16), `MOUSE_BUTTONS`, `SYSTEM_FLAGS`, `NETPLAY` (local player index bits 0–1, active flag bit 2) | Up to 4 controllers (8 buttons each), mouse, and keyboard                                                                                    |
| **Audio**                        | 4-channel chiptune synth (`tone`)                                                                                                               | 4-channel configurable-waveform synthesizer + built-in SFX/music tracker                                                                     |
| **Languages & Cartridge Format** | Any language compiling to Wasm32 (C, Rust, Zig, AssemblyScript, Go, MoonBit, Roc via Wasm host)                                                 | Lua, JS, Ruby, MoonScript, Fennel, Squirrel, Wren, and **WebAssembly**; `.tic` or PNG (`caRt` chunk)                                         |
| **Host Targets**                 | Web runtime, native CLI/desktop, embedded, and libretro cores                                                                                   | Windows, Linux (`x64`/`arm64`), macOS (including Metal/AppKit/Swift backend), Android, Raspberry Pi, Switch, 3DS, **libretro**, WebGL/WebGPU |

### WASM-4 Memory-Mapped ABI Highlights

- **Direct Framebuffer & Draw Colors**: Games write 4-bit palette indexes (`1`–`4`, or `0` for transparent) into `DRAW_COLORS` for host-accelerated drawing primitives or poke the 2-bpp `FRAMEBUFFER` directly ([WASM-4 Memory Layout](https://wasm4.org/docs/reference/memory/)).
- **Mobile & Framebuffer Controls**: `SYSTEM_FLAGS` bit 0 (`SYSTEM_PRESERVE_FRAMEBUFFER`) disables per-frame clearing, while bit 1 (`SYSTEM_HIDE_GAMEPAD_OVERLAY`) lets touch-native games hide the mobile virtual pad.
- **Built-in Deterministic Snapshot Potential**: Because the entire machine state fits inside a single 64 KB Wasm linear memory page, savestates, rewind ring buffers, and rollback netcode snapshots are trivial `memcpy` operations.

### TIC-80 Ecosystem & Libretro Bridge

- **Source-Buildable Pro Mode**: While binary PRO builds are distributed on itch.io to fund development, the full PRO feature set (text-format cartridges for Git VCS, 8 memory banks, editor-stripped exports) compiles directly from source via `cmake .. -DBUILD_PRO=On` ([nesbox/TIC-80](https://github.com/nesbox/tic-80)).
- **Libretro Core Parity**: TIC-80 ships an official libretro core target, enabling `.tic` cartridges to run inside RetroArch and other libretro frontends alongside classic arcade hardware ([libretro API & RetroArch Frontends](../software-tools/libretro-api-retroarch-wasm-android-frontends.md)).

## Relevance to ROC Arcade Catalog (`#28437`) & `id`

1. **Roc-to-WASM-4 / Fantasy-Host Target**: [Roc](../software-tools/roc.md)'s pure platform/application split maps cleanly onto a WASM-4-style 64 KB host ABI—an application exports pure `init` / `update` state transitions while the tiny Wasm host owns the framebuffer, 4-channel audio ([MML & WebAudio Chiptune](../software-tools/mml-webaudio-chiptune.md)), and deterministic input polling.
2. **Trivial Replay & Rollback Compatibility**: A 64 KB linear-memory boundary makes [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md), [ID Run v1](../protocols-standards/id-run-v1.md) verification, and [GGPO/GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md) dramatically cheaper than full-engine heap serialization.
3. **Accessibility Trade-Off**: Fixed-pixel fantasy framebuffers expose no semantic DOM tree to screen readers by default; web/Android hosts must pair canvas rendering with an accessibility tree bridge ([AccessKit & ARIA Canvas](../software-tools/accesskit-aria-canvas.md), [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)).

## Related Catalog Entries

- [libretro Core API & RetroArch Wasm/Android Frontends](../software-tools/libretro-api-retroarch-wasm-android-frontends.md)
- [GGPO & GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)
- [Roc Language](../software-tools/roc.md)
- [WASI Preview 2 & Component Model](../protocols-standards/wasi-preview2-component-model.md)
- [MML & WebAudio Chiptune](../software-tools/mml-webaudio-chiptune.md)

## Sources

- [WASM-4 Documentation — Memory Layout](https://wasm4.org/docs/reference/memory/)
- [nesbox/TIC-80 (GitHub)](https://github.com/nesbox/tic-80)
- [TIC-80 Technical Specifications Overview](https://simple.wikipedia.org/wiki/TIC-80)

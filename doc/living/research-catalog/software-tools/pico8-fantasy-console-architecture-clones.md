# PICO-8 Fantasy Console Architecture: Memory Map, Token Budgets & Design Lessons

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Overview

Lexaloffle's **PICO-8** popularized the modern "fantasy console" genre by coupling a tight, memory-mapped 8-bit virtual machine with built-in sprite, map, SFX, and music editors and a single-file cartridge distribution format. Although PICO-8's official runtime is proprietary, its hardware-inspired constraints—specifically its **64 KiB memory map**, **16.16 fixed-point Lua numbers**, and **8,192-token budget**—provide a proven blueprint for small, deterministic, instantly playable games in the **ROC Arcade Catalog (`#28437`)**.

## Verified Technical Specifications & Memory Layout

| Subsystem              | PICO-8 Specification ([PICO-8 API](https://pico-8.github.io/pico8-api/), [PICO-8 Memory Wiki](https://pico-8.fandom.com/wiki/Memory))                                                                                                                                         |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Display & Palette**  | `128×128` px, 16-color fixed palette (4-bit nybble/pixel = 8 KiB screen buffer at `0x6000..0x7fff`)                                                                                                                                                                           |
| **Numeric Model**      | Signed 16.16 fixed-point (`-32768.0` to `32767.99`)—inherently deterministic across CPUs                                                                                                                                                                                      |
| **Cartridge Limits**   | **32 KB** cart size, **8,192 Lua AST tokens**, 65K characters ([Lexaloffle BBS](https://www.lexaloffle.com/bbs/?pid=30965))                                                                                                                                                   |
| **Addressable Memory** | 64 KiB base + extended RAM (`0x0000` gfx, `0x1000` shared gfx2/map2, `0x2000` map, `0x3100` song, `0x3200` SFX, `0x5e00` 256 B persistent cart data, `0x5f00` draw state, `0x5f40` HW/RNG state, `0x5f80` 128 B GPIO, `0x6000` screen, `0x8000..0xffff` extended RAM buffers) |
| **Audio**              | 4-channel synth, 64 music frames, 64 SFX slots (slots `0..7` can serve as 64-step 8-bit custom waveforms)                                                                                                                                                                     |
| **Input & CPU Budget** | 6-button pad (up to 8 players mapped at `0x5f4c..0x5f53`) plus per-frame cycle accounting                                                                                                                                                                                     |

### Key Architectural Takeaways

- **Memory-Mapped Determinism**: Even PICO-8's PRNG state lives in addressable memory (`0x5f44`/`0x5f46`), and all math uses 16.16 fixed-point arithmetic—eliminating cross-platform floating-point drift in physics and replays ([Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)).
- **Shared Sprite/Map Region (`0x1000..0x1fff`)**: Letting games trade lower sprite rows for extra map tiles teaches an elegant resource-budgeting pattern without complicating the host ABI.
- **Proprietary Runtime Trade-Off**: Because Lexaloffle's official PICO-8 binary and `.p8.png` toolchain are closed-source, open-source platforms like [Roc](../software-tools/roc.md) / `#28437` should treat PICO-8 as a _design reference_ while targeting open Wasm/MIT host runtimes (see also [Picotron Fantasy Workstation (Starter Draft)](../software-tools/picotron-fantasy-workstation-architecture.md)).

## Relevance to ROC Arcade Catalog (`#28437`)

1. **Fixed-Point Arcade Math**: Adopting deterministic fixed-point integer math (like PICO-8's 16.16) for ROC Arcade titles guarantees identical replays across x86_64, Android ARM64, and browser Wasm32 ([ID Run v1](../protocols-standards/id-run-v1.md)).
2. **Compact Audio Bank Model**: PICO-8's 64-slot SFX + 4-channel pattern format complements [MML & WebAudio Chiptune](../software-tools/mml-webaudio-chiptune.md) for tiny zero-asset-download web cartridges.

## Related Catalog Entries

- [Picotron Fantasy Workstation Architecture (Starter Draft)](../software-tools/picotron-fantasy-workstation-architecture.md)
- [Macroquad & Miniquad Rust 2D Wasm/Android Frameworks (Starter Draft)](../software-tools/macroquad-ggez-miniquad-rust-wasm-2d.md)
- [MML & WebAudio Chiptune](../software-tools/mml-webaudio-chiptune.md)
- [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)

## Sources

- [PICO-8 API Cheatsheet](https://pico-8.github.io/pico8-api/)
- [PICO-8 Community Wiki — Memory Map](https://pico-8.fandom.com/wiki/Memory)
- [Lexaloffle BBS — 32 KB / 8192 Token Cartridge Constraints](https://www.lexaloffle.com/bbs/?pid=30965)

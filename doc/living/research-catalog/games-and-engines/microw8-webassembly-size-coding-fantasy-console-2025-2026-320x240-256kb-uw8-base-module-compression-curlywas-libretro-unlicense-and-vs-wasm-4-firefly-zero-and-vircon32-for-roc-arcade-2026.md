# MicroW8 (2025–2026): WebAssembly Size-Coding Fantasy Console, 256 KB Linear Memory, `.uw8` Base-Module Compression, `uw8 filter-exports`, 10 KB Offline Web Host, and Comparison vs. WASM-4, Firefly Zero, and Vircon32 for ROC Arcade

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Program / Tracking Refs**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Snapshot Date**: 2027-01-01
- **Repository & License**: [`exoticorn/microw8`](https://github.com/exoticorn/microw8) (Dennis Ranke; **The Unlicense** / public domain dedication)

## 1. Executive Summary

While [WASM-4 and Firefly Zero](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md) established WebAssembly as a clean, multi-language fantasy-console cartridge ISA (Rust, Zig, C, AssemblyScript, Go), **`MicroW8`** (`exoticorn/microw8`) pushes WebAssembly fantasy-console engineering in a distinct direction: **maximum code density, higher 256-color resolution (`320×240`), zero-boilerplate `.uw8` base-module compression, an ultra-tiny (~10 KB) offline HTML5 player, and an Unlicense-licensed official RetroArch/libretro core (`uw8_libretro`, zero BIOS)** ([MicroW8 GitHub](https://github.com/exoticorn/microw8), [Libretro MicroW8 Docs](https://docs.libretro.com/library/microw8/)).

Originally created by Dennis Ranke (`exoticorn`) to test whether WebAssembly could rival TIC-80/PICO-8 in 128–256-byte size-coding competitions—producing complete animated demos like `Fireworks` (127 bytes) and `Technotunnel` (158 bytes)—MicroW8 deliberately scales up to full 256 KB games in **CurlyWas**, **WAT**, **C**, **Rust**, and **Zig** ([SizeCoding MicroW8 Wiki](http://www.sizecoding.org/wiki/MicroW8)). Its cartridge packing (`uw8 pack`), dead-export stripping (`uw8 filter-exports`), constant-seed `xorshift64*` determinism, and frame-timeout watchdog (`-t FRAMES`) offer directly reusable patterns for **ROC Arcade (`#28437`)**.

---

## 2. Architecture & Hardware Contract

### 2.1 Fixed Memory-Mapped WebAssembly ABI

- **Linear Memory (`env.memory`)**: Cartridges import exactly **256 KB** (`4` WebAssembly 64 KB memory pages) and are capped at **256 KB** of Wasm module size ([MicroW8 Official Docs](https://exoticorn.github.io/microw8/docs/)).
- **Graphics (`320×240` @ `60 Hz`, 8bpp Indexed)**:
  - Fixed `320×240` 8bpp framebuffer starting at offset `120` in linear memory, paired with a customizable 32bpp RGBA palette at `0x13000`.
  - The default palette packs 12 hues × 16 shades (`192` entries) plus shiftable 1/2/4/8/16/32-color variants of Sweetie16 in the upper 64 indices—optimized for concise shader/size-coding palette math ([SizeCoding MicroW8 Wiki](http://www.sizecoding.org/wiki/MicroW8)).
- **Audio (`44,100 Hz` 4-Channel Memory-Mapped Synth)**:
  - Four channels with selectable `rect`, `saw`, `tri`, and `noise` waveforms and independent volume (positioned between AY/YM and SID chiptune capability), controlled via **32 memory-mapped sound registers** inside a relocatable 1024-byte working buffer (pointer stored at `0x12c78`, defaulting to `0x00050`) ([MicroW8 Official Docs](https://exoticorn.github.io/microw8/docs/), [Code7 Wasm Fantasy Consoles](https://c7.se/webassembly-fantasy-consoles/)).
- **Lifecycle, Determinism & Runaway Protection**:
  - Modules export optional `start()` (called once on load) and required `upd()` (called at `60 Hz`).
  - Built-in `xorshift64*` PRNG starts from a **constant deterministic seed** on every boot unless the cartridge explicitly re-seeds it.
  - `uw8 run -t FRAMES` enforces a hard execution watchdog (default `30` frames = `0.5s`) that forcibly terminates stuck `start()`/`upd()` calls—preventing infinite loops from locking up the host.

### 2.2 `.uw8` Cartridge Format, `uw8 filter-exports`, and ~10 KB Offline Web Host

- **Base-Module Section Inheritance (`.uw8` Format v01)**: Standard `.wasm` binaries waste dozens to hundreds of bytes repeating the 8-byte Wasm header, import tables, and type signatures. MicroW8's `.uw8` format strips the 8-byte header, omits boilerplate sections by inheriting them from a canonical **MicroW8 base module**, and applies configurable compression (`-l 0..9`), while `uw8 unpack` losslessly reconstructs a standard `.wasm` binary ([MicroW8 Official Docs](https://exoticorn.github.io/microw8/docs/)).
- **ABI-Aware Dead-Code Elimination (`uw8 filter-exports`)**: Reads a compiled `.wasm` binary (e.g., from Rust, Zig, or C), deletes every export not part of the MicroW8 ABI plus all newly unreachable functions/data—shrinking high-level compiler output before packing.
- **~10 KB Self-Contained Web Runtime (`microw8.html`)**: Designed to ship alongside a `.uw8` cartridge inside a plain ZIP or static directory (auto-loading a matching `.uw8` filename or `cart.uw8`), ensuring offline browser playability and permanent version pinning without external CDN dependencies.
- **Official Libretro Core (`uw8_libretro`)**: Licensed under **The Unlicense** (`display_version = 0.2.2`, zero BIOS files, `.uw8` and `.wasm` extensions), integrated into RetroArch and handheld distros such as HippOS across PC, Raspberry Pi, and ARM handhelds ([`uw8_libretro.info`](https://github.com/libretro/libretro-super/blob/master/dist/info/uw8_libretro.info), [HippOS MicroW8 Docs](https://hippos-linux.org/docs/systems/microw8/)).

---

## 3. Comparison Matrix: WebAssembly & 32-Bit Fantasy Consoles

| Dimension           | `MicroW8` (`0.2.2`)                                               | `WASM-4`                                  | `Firefly Zero`                                  | `Vircon32` (`v1.2`)                                     | `TIC-80` (`1.4.1`)                |
| ------------------- | ----------------------------------------------------------------- | ----------------------------------------- | ----------------------------------------------- | ------------------------------------------------------- | --------------------------------- |
| **License**         | **The Unlicense**                                                 | ISC                                       | MIT / Apache-2.0                                | BSD-3-Clause                                            | MIT (core) / Pro                  |
| **ISA / Languages** | Wasm (`CurlyWas`, WAT, C, Rust, Zig)                              | Wasm (C, Rust, Zig, Go, AS, etc.)         | Wasm (`wasmi` handheld; Rust, Zig, Go, C, etc.) | Custom 32-bit RISC ISA (C, ASM)                         | Lua, JS, Wren, Python, Wasm, etc. |
| **Display**         | **`320×240` @ 60 Hz, 256 colors** (8bpp)                          | `160×160` @ 60 Hz, 4 colors (2bpp)        | `240×160`, 16 colors                            | `640×360` (16:9), 24-bit texture atlases                | `240×136`, 16 colors              |
| **RAM / Cart Cap**  | **256 KB RAM** / 256 KB Wasm                                      | 64 KB RAM / 64 KB Wasm                    | Hardware-constrained handheld (`wasmi`)         | 16 MB RAM / 1 MB memcard                                | 256 KB RAM                        |
| **Audio**           | 4-ch synth (32 memory-mapped regs, 44.1 kHz)                      | 4-ch (2 pulse, 1 tri, 1 noise)            | Multi-node audio graph                          | 16-ch stereo 44.1 kHz PCM                               | 4-ch tracker + waveform           |
| **Input**           | 1 gamepad (D-pad + 4 buttons)                                     | 4 gamepads (D-pad + 2 buttons) + mouse    | Physical handheld controls                      | 4 gamepads (D-pad + 7 buttons)                          | 4 gamepads + mouse/kb             |
| **Web / Libretro**  | **~10 KB `microw8.html`** + official `uw8_libretro` (no BIOS)     | Official web runtime + rollback netplay   | Browser + dedicated handheld                    | Web + official `vircon32` libretro                      | Web + libretro                    |
| **Unique Strength** | `.uw8` base-module delta packing + `filter-exports` + 127 B demos | Minimal 64 KB Wasm ABI + built-in netplay | Real open handheld hardware + Zig/Rust SDKs     | Full custom 32-bit console spec + 16:9 HD-ish pixel art | Built-in fantasy OS editors       |

---

## 4. Actionable Takeaways for ROC Arcade (`#28437`)

1. **Adopt `uw8 filter-exports` + Base-Module Stripping for ROC Arcade Wasm Cartridges**:
   - Roc-compiled Wasm modules carry predictable host-ABI imports and runtime boilerplate. An ABI-aware post-link pass modeled on `uw8 filter-exports` (pruning non-ABI exports and unreachable code) plus optional base-module section factoring can cut ROC Arcade cartridge sizes substantially for instant browser loading.
2. **Enforce a Mandatory Frame-Timeout Watchdog (`-t FRAMES`) & Constant-Seed PRNG**:
   - MicroW8's `0.5s` frame execution timeout and deterministic constant-seed `xorshift64*` startup ensure untrusted community cartridges can never freeze the browser tab and produce identical replay streams out of the box—essential for ROC Arcade leaderboards and headless CI smoke tests.
3. **Keep the Browser Player Host Tiny & Self-Contained (`microw8.html` ~10 KB Pattern)**:
   - Pairing ROC Arcade cartridges with a minimal, zero-CDN offline HTML loader (following both MicroW8's ~10 KB `microw8.html` and [Bitsy's single-file HTML preservation model](./bitsy-8x-microstudio-and-lowres-nx-2025-2026-browser-first-fantasy-consoles-tile-sprite-basic-microscript-single-file-html-and-vs-pico-8-tic-80-decker-for-roc-arcade-2026.md)) guarantees every archived ROC Arcade release remains playable offline years later.
4. **Watch the Single-Player Input Limit**: Unlike WASM-4 or Vircon32 (4 gamepads), MicroW8 caps input at 1 gamepad—ROC Arcade should preserve multi-controller (`4`-player) input slots in its host ABI from day one.

---

## 5. Related Entries in This Catalog

- [WASM-4 and Firefly Zero (2025–2026): WebAssembly Fantasy Consoles & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [Firefly Zero Zig SDK & Multi-Language Wasm Cartridge ABI (2026)](./firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026.md)
- [Vircon32 32-Bit Virtual Console, Embedded BIOS & Libretro Save-State Trade-offs (2026)](./vircon32-32bit-virtual-console-embedded-bios-libretro-v17-savestate-tradeoffs-and-roc-arcade-2026.md)
- [Bitsy `v8.x`, `microStudio`, and `LowRes NX` (2025–2026): Browser-First Fantasy Consoles](./bitsy-8x-microstudio-and-lowres-nx-2025-2026-browser-first-fantasy-consoles-tile-sprite-basic-microscript-single-file-html-and-vs-pico-8-tic-80-decker-for-roc-arcade-2026.md)
- [TIC-80 `1.2`–`1.4.1` Multi-Backend, Libretro & MIT/Pro Model (2026)](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md)
- [PICO-8 `0.2.6`–`0.2.7` (2024–2026): Untrusted Cart Sandboxing & Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
- [Uxn / Varvara 16-Bit Virtual Machine & ROM Ecosystem (2026)](./uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026.md)

## 6. Primary Sources

- Dennis Ranke (`exoticorn`) — [`exoticorn/microw8` GitHub Repository](https://github.com/exoticorn/microw8) and [MicroW8 Official Documentation (Memory Map, Sound Registers, `uw8` CLI, `.uw8` Format v01, `microw8.html`)](https://exoticorn.github.io/microw8/docs/).
- Libretro & Distribution — [Libretro MicroW8 Core Documentation](https://docs.libretro.com/library/microw8/), [`uw8_libretro.info` (The Unlicense, `0.2.2`, zero firmware)](https://github.com/libretro/libretro-super/blob/master/dist/info/uw8_libretro.info), and [HippOS MicroW8 System Docs (Dec 2026)](https://hippos-linux.org/docs/systems/microw8/).
- Community & Comparisons — [SizeCoding Wiki: MicroW8 (Jun 2025)](http://www.sizecoding.org/wiki/MicroW8), [Code7 Interactive: WebAssembly Fantasy Consoles (WASM-4 vs. MicroW8 vs. TIC-80)](https://c7.se/webassembly-fantasy-consoles/), and [Encounter 256-Byte MicroW8 Breakdown](https://github.com/ilmenit/sizecoding/blob/main/Encounter/Encounter.md).

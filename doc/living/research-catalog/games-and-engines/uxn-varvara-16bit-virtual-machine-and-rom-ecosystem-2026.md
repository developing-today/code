# Uxn / Varvara: 16-Bit Stack Virtual Machine, Device-Port ABI & Portable ROM Ecosystem (2026)

- **Slug**: `uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [WASM-4 & Firefly Zero (2025-2026): 64 KB ROMs, Wasmi Handhelds & Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [JOTEGO jtcores/JTFRAME, SuperStation One & Analogue Pocket openFPGA Arcade (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
  - [Picotron 0.2 to 0.3 Beta (2026): Fantasy Workstation, POD Filesystem & PFX6416](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [Starter: Uxn/Varvara Device-Port ABI & 64 KB ROM Lessons for ROC Arcade](./uxn-varvara-device-port-abi-and-64kb-rom-lessons-for-roc-arcade.md)

## Executive Summary

**Uxn** is a tiny, portable 8/16-bit stack virtual machine created by Hundred Rabbits (Devine Lu Linvega & Rek Bell) and programmed in **Uxntal** assembly, while **Varvara** is the standard peripheral specification layered on top of an Uxn CPU ([Uxntal Reference](https://wiki.xxiivv.com/site/uxntal.html), [Hundred Rabbits Devlog](https://rabbits.srht.site/decadv/)). Unlike heavier fantasy workstations that ship full scripting runtimes and OS abstractions, Uxn + Varvara separates the **compute core** (a tiny deterministic stack machine with **64 KB RAM**, **32 standard opcodes + 8 immediate opcodes**, and two circular stacks — working stack and return stack) from the **host I/O contract** (16 memory-mapped device pages of 16 bytes each).

Because the entire CPU + device contract fits in a few hundred lines of C, Rust, or Verilog, identical `.rom` files run unmodified across desktop OSes, web browsers, handhelds, and even bare-metal FPGA hardware such as **Varvara FPGA** on the Analogue Pocket's `openFPGA` platform ([Analogue Pocket openFPGA Cores Guide](https://www.timeextension.com/guides/all-analogue-pocket-openfpga-cores-and-where-to-download-them), [CCC Audio Archive](https://media.ccc.de/podcast-audio-only.xml)).

## Architecture & Specification

### Uxn CPU Core (Verified)

1. **Opcode Set**: **32 standard opcodes** (stack manipulation, arithmetic, bitwise logic, memory access, device I/O) plus **8 immediate opcodes** (`LIT`, `JCI`, `JMI`, `JSI`, and their short/keep/return variants), parameterized by three single-bit mode flags (`2` for 16-bit short mode, `k` for keep mode, `r` for return-stack mode) ([Uxntal Reference](https://wiki.xxiivv.com/site/uxntal.html)).
2. **Dual-Stack Model**: Separate **working stack** and **return stack** (256 bytes each, wrapping cleanly on 8-bit pointers), eliminating frame-pointer overhead and making stack-state snapshots trivial to serialize.
3. **Flat 64 KB Address Space**: Every ROM loads at `0x0100` inside a **64 KB RAM** space (with zero-page `0x0000`–`0x00ff` available for fast variables). Because total VM memory is bounded at 64 KB + 512 B stacks + 256 B device memory, an entire machine state is ~65 KB — smaller than a single uncompressed 720p sprite sheet.

### Varvara Peripheral Contract (Verified)

Varvara defines a fixed, memory-mapped **device bus** (accessed via `DEI` / `DEO` opcodes) where each peripheral occupies a 16-byte page and registers an event vector callback when input or frame ticks arrive ([Uxntal Reference](https://wiki.xxiivv.com/site/uxntal.html)):

- **System**: Expansion memory, debug inspection, color theme palette registers, and clean halt/exit state.
- **Console**: Byte-stream stdin/stdout/stderr vectors for CLI tools, assemblers, and headless testing.
- **Screen**: Configurable pixel canvas with foreground/background layers, 1-bit and 2-bit sprite blitting, auto-advance draw registers, and a 60 Hz frame vector.
- **Audio**: Four polyphonic sample/envelope channels with pitch, ADSR, volume, and output-level registers.
- **Controller & Mouse**: Standard D-pad + action button bitmask, ASCII key events, and pointer coordinates/buttons/scroll.
- **File & Datetime**: Sandboxed host file streaming (chunked read/write/delete) and calendar/clock queries.

## Design Trade-Offs & Failure Modes

| Dimension                     | Uxn / Varvara                                                                | WASM-4                                     | ROC Arcade Host (`#28437`)                       |
| ----------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------ | ------------------------------------------------ |
| **Instruction Set / Runtime** | Custom 32+8 opcode stack VM (Uxntal)                                         | WebAssembly (`wasm32`)                     | Roc compiled to native/Wasm guest                |
| **Memory Footprint**          | **64 KB RAM** + 512 B stacks + 256 B devices                                 | **64 KB linear memory**                    | Fixed-budget deterministic state struct          |
| **I/O Boundary**              | 16-byte memory-mapped device ports + event vectors (`DEI`/`DEO`)             | Memory-mapped framebuffer + host imports   | Pure-functional step + effect/command buffer     |
| **Portability & Longevity**   | Extreme: trivial C/Rust/JS/FPGA re-implementation (including _Varvara FPGA_) | High: any Wasm runtime + `wasmi` handhelds | High if host ABI stays tiny and versioned        |
| **Authoring Ergonomics**      | Low-level stack assembly (`Uxntal`); steep for complex game logic            | Rust, Zig, C, AssemblyScript, Go, etc.     | High-level pure-functional Roc with static types |

- **Strengths**: Zero external dependencies, sub-millisecond cold start, trivial deterministic state capture (~65 KB), and multi-decade archival survivability because anyone can re-implement the VM from a one-page spec.
- **Limitations**: Uxntal's low-level stack discipline raises the barrier for multi-developer teams; complex physics or rich UI requires significant boilerplate; audio is limited to four simple sample channels without hardware DSP effects.

## Relevance to `developing-today/code` (ROC Arcade `#28437`)

1. **Strict Separation of Compute Core vs. Peripheral Spec**: Uxn (CPU) vs. Varvara (devices) mirrors how ROC Arcade should separate the **Roc cartridge logic** from the **Arcade Host Peripheral Contract** (screen, audio, controller, save/file, console) so the same cartridge runs identically in desktop, Web/Wasm, headless CI, and embedded/handheld hosts.
2. **Vector-Driven Event Loop**: Varvara's explicit event vectors (screen 60 Hz tick, controller event, console byte) show how a minimal host can drive cartridges without exposing OS threads, sockets, or wall-clock drift.
3. **Tiny State Footprint for Rollback & Rewind**: Keeping cartridge state bounded (tens of kilobytes) makes continuous rewind, deterministic replay, and automated regression snapshots effortless.

## Primary Citations

1. [Uxntal Reference (XXIIVV Wiki)](https://wiki.xxiivv.com/site/uxntal.html) — 32 standard + 8 immediate opcodes, working/return stacks, 64 KB RAM, Varvara device-port architecture.
2. [Hundred Rabbits Devlog (decadv)](https://rabbits.srht.site/decadv/) — Uxn/Varvara ecosystem design philosophy and ongoing ROM tooling.
3. [All Analogue Pocket openFPGA Cores Guide (Time Extension)](https://www.timeextension.com/guides/all-analogue-pocket-openfpga-cores-and-where-to-download-them) — Confirmation of the _Varvara FPGA_ core running Uxn/Varvara ROMs directly on Analogue Pocket hardware.
4. [CCC Media Audio Archive](https://media.ccc.de/podcast-audio-only.xml) — Community coverage of Uxn/Varvara minimal-computing architecture and FPGA ports.

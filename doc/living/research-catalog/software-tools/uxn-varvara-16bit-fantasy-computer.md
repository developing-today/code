# Uxn & Varvara: 8-bit/16-bit Stack-Machine Virtual Computer for Portable Games & Tools

- **Status:** `Deep Research Complete (r2)`
- **Category:** `software-tool`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`permacomputing-minimal-vm-game-preservation.md`](../topics-concepts/permacomputing-minimal-vm-game-preservation.md), [`deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md), [`mml-webaudio-chiptune.md`](mml-webaudio-chiptune.md), [`roc.md`](roc.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**Uxn** (created by Hundred Rabbits / Devine Lu Linvega) is an ultra-minimal 8-bit/16-bit stack-based virtual machine ISA, paired with **Varvara**, a standardized 16-device I/O computer specification ([Varvara Specification](https://wiki.xxiivv.com/site/varvara.html), [Uxn Implementation Guide](https://github.com/DeltaF1/uxn-impl-guide)). Unlike fantasy consoles that ship a monolithic scripting runtime (Lua/JS), Uxn defines a tiny, self-contained bytecode machine (~100–300 lines of C/Rust/Zig) capable of running identical `.rom` files across desktop, browser Wasm, Android, Playdate, GBA, Nintendo DS, and bare-metal microcontrollers for decades.

## 2. Architecture, Mechanics & Specification

### 2.1 Uxn CPU & Memory Model

- **Addressable RAM**: `64 KiB` (`0x0000`–`0xffff`) main working memory, plus up to 16 optional `64 KiB` expansion banks accessible via the `System/expansion` port (operations do not cross bank boundaries) ([Varvara Specification](https://wiki.xxiivv.com/site/varvara.html)).
- **Dual Circular Stacks**: Two `256`-byte stacks — a working/data stack and a return stack — wrapping cleanly on 8-bit overflow with zero heap allocation or garbage collector ([Uxntal — Rosetta Code](https://rosettacode.org/wiki/Category:Uxntal)).
- **32-Opcode ISA + 3 Mode Flags**: Each regular instruction accepts orthogonal bit-flags: `2` (16-bit short mode), `r` (operate on return stack), and `k` (keep operands on stack without popping). I/O uses just two instructions (`DEI` device-in, `DEO` device-out) addressing a 256-byte device page (16 devices × 16 ports).

### 2.2 Varvara Event-Driven Device Model

Varvara replaces busy-wait polling loops with **event vectors** — 16-bit memory addresses invoked by the host when an external event arrives ([Varvara Specification](https://wiki.xxiivv.com/site/varvara.html)):

- **System (`0x00`)**: Holds 3 RGB shorts (`System/red*`, `green*`, `blue*`) defining the 4-color global palette, plus expansion bank copies and debug/halt ports.
- **Console (`0x10`)**: Byte-stream stdin/stdout/stderr for CLI tools and piping (`uxncli`).
- **Screen (`0x20`)**: Fires `Screen/vector*` at `60 Hz`; renders to two independent layers (background + foreground where color `0` is transparent) via `Screen/pixel` and `Screen/sprite` with auto-increment cursor flags (`Screen/auto`).
- **Audio (`0x30`–`0x60`)**: Four independent 8-bit sampled audio channels with ADSR envelopes, stereo volume (`Audio/volume`), and pitch/length ports.
- **Controller (`0x80`) & Mouse (`0x90`)**: An 8-bit NES-style button bitmask (`Controller/button`) plus ASCII key port (`Controller/key`), and signed-short mouse position/buttons/scroll deltas.
- **File (`0xa0`–`0xb0`) & Datetime (`0xc0`)**: Sandboxed file I/O strictly confined to the working directory (no escaping parent paths) and real-time clock polling.

## 3. History, Evolution & Trade-Offs

| Dimension            | Uxn / Varvara                                       | PICO-8                           | WASM-4                                         |
| :------------------- | :-------------------------------------------------- | :------------------------------- | :--------------------------------------------- |
| **Core VM**          | Custom 32-op stack VM (`64 KiB` RAM)                | Lua 5.2 subset (proprietary)     | WebAssembly MVP (`64 KiB` linear RAM)          |
| **Execution model**  | Event-driven device vectors (`Screen/vector` 60 Hz) | `_update()` / `_draw()`          | `update()` at 60 Hz                            |
| **Palette / Layers** | 4 colors (12-bit RGB), 2 layers (BG + FG)           | 16 fixed colors, 1 layer         | 4 customizable colors, 1 framebuffer           |
| **Self-hosting**     | Full Uxntal assembler & editors run inside Uxn      | Built-in code/sprite/map editors | External host compilers (Rust/Zig/C/Roc)       |
| **Determinism**      | Fully deterministic excluding `Datetime` & `File`   | Fixed-point 16.16 Lua numbers    | Deterministic Wasm (float ops still need care) |

- **Strengths**: Trivial to port and audit; `.rom` binaries are typically `2–32 KiB`; event-driven vectors idle at near-zero CPU when nothing changes (great for battery-powered handhelds and permacomputing).
- **Trade-offs**: Programming directly in Uxntal (Forth-like assembly) has a steep ergonomics curve for large games; 4 colors and 64 KiB RAM constrain art direction; no hardware floating-point or SIMD.

## 4. Failure Modes & Operational Gotchas

1. **Non-deterministic `Datetime` leaks**: Any game that seeds RNG from Varvara's `Datetime` device breaks deterministic replay unless the host intercepts and records/replays `Datetime` reads.
2. **Circular stack underflow/overflow**: Because the 256-byte stacks wrap silently instead of trapping, subtle stack-balance bugs corrupt older stack frames rather than crashing immediately.
3. **60 Hz vector overrun**: If a `Screen/vector*` handler takes longer than `16.67 ms` on slow hardware, frame pacing slips unless the host decouples emulation ticks from display vsync.

## 5. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm**: A complete Uxn + Varvara host compiles to `< 30 KiB` of Wasm (zero heavy runtime dependencies) and maps cleanly to a `<canvas>` + `AudioWorklet` + Pointer/Gamepad events.
- **Android / Handhelds**: Native C/Rust Uxn emulators run effortlessly on Android and low-power ARM64 Linux handhelds with negligible battery draw, and the NES-style 8-bit `Controller/button` port maps 1:1 to D-pad + face buttons.

## 6. Evidence Quality & Source Separation

- **Verified facts**: `64 KiB` RAM, 16 expansion banks, dual 256-byte stacks, `2`/`r`/`k` flags, 16 devices × 16 ports, 60 Hz `Screen/vector*`, 2 layers with color-0 transparency, NES-style 8-bit `Controller/button`, and sandboxed working-directory `File` device are directly verified in the official Varvara specification and implementation guides.
- **Design synthesis**: Relevance to Roc Arcade's host ABI and replay recording is architectural synthesis for `developing-today/code`.

## 7. Related Entities for Recursive Discovery

- [`permacomputing-minimal-vm-game-preservation.md`](../topics-concepts/permacomputing-minimal-vm-game-preservation.md) — Permacomputing philosophy & long-horizon VM design (Uxn, CHIP-8, BytePusher).
- **Uxntal & Drifblim** — Self-hosted Uxntal assembler written in Uxntal.
- **WASM-4 & TIC-80** — Sibling constrained virtual consoles targeting Wasm and Lua/multi-language workflows.

## Supplemental: Relevance to `developing-today/code`

- **ROC Arcade Catalog (`#28437`) host ABI lesson**: Varvara's separation of a pure VM core from a tiny, fixed, sandboxed device table (`Screen`, `Audio`, `Controller`, `File`) is an ideal blueprint for Roc Arcade's pure-functional game platform — keeping game logic 100% deterministic by passing explicit frame/input state and forbidding ambient clock/filesystem reads.
- **Instant-load arcade cartridges**: Keeping arcade ROMs/Wasm modules under `64–256 KiB` with event-driven ticks enables sub-100ms cold starts across Cloudflare Edge, desktop, and Android.

## 8. Primary Citations & Links

- [XXIIVV — Varvara Specification](https://wiki.xxiivv.com/site/varvara.html)
- [Uxn Implementation Guide — DeltaF1 (GitHub)](https://github.com/DeltaF1/uxn-impl-guide)
- [Uxntal — Rosetta Code](https://rosettacode.org/wiki/Category:Uxntal)

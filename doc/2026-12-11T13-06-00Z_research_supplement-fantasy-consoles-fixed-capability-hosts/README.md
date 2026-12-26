# Supplement — Fantasy Consoles & Emulators as Fixed-Capability Platform Hosts (`IDEA-0453`)

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track F record, §3 (`3.1`–`3.3`, `IDEA-0453`) — [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Cells covered:** `F19`–`F21` (batch `21513-b18`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track F §3 (`IDEA-0453`) argues that **fantasy consoles and fixed-capability emulator hosts** are the ideal stress test for ID's Track D capability machinery: they expose a tiny, finite, strictly bounded hardware contract (fixed framebuffer, fixed audio channels, fixed gamepad bits, tiny persistent save RAM, zero ambient filesystem or network) that guarantees decades-long portability and deterministic replay. This supplement anchors Track F §3.2–3.3 in five primary console, VM, and core-ABI specifications.

## 2. Fixed-capability hardware envelopes — WASM-4, TIC-80 & Uxn/Varvara (`F19`)

| Host System       | Execution Model                                       | Display & Memory Envelope                                              | I/O & Persistence Surface                                                                                                | Source |
| :---------------- | :---------------------------------------------------- | :--------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------- | :----- |
| **WASM-4**        | WebAssembly (`wasm32`) guest                          | `160x160` 4-color framebuffer; `64 KiB` linear RAM (`0x0000`–`0xFFFF`) | Memory-mapped gamepad/mouse registers, 4-channel tone synth, `1024 B` persistent disk save (`diskr`/`diskw`)             | S1     |
| **TIC-80**        | Multi-language fantasy computer (Lua/JS/Wasm/etc.)    | `240x136` 16-color display; bank-switched RAM/VRAM/sprites/map         | 4-channel chiptune audio, 4 gamepads + mouse/keyboard, cartridge-embedded persistent memory                              | S2     |
| **Uxn / Varvara** | 8-bit dual-stack VM (`256`-byte stacks, `64 KiB` RAM) | Vector-driven pixel/sprite `Screen` device                             | 16 standardized 16-byte device ports (`System`, `Console`, `Screen`, `Audio`, `Controller`, `Mouse`, `File`, `Datetime`) | S3     |

- **Why Uxn/Varvara & WASM-4 matter for ID (inference):** Both prove that a complete, expressive interactive platform can be specified in a single page of fixed capability ports (`Screen`, `Audio`, `Controller`, `SaveSlot`) with zero OS dependencies — making every guest binary trivially portable across native desktop, browser, and Kitty-capable terminal hosts.

## 3. Standardized core-to-frontend decoupling — Libretro & WebAssembly Core (`F20`)

- **Libretro Core ABI (RetroArch, source S4):** Decouples emulator/game **cores** from **frontends** via a minimal C callback contract (`retro_run` for one deterministic frame step, `retro_serialize` / `retro_unserialize` for exact state snapshots, and frontend-registered callbacks for video frames, audio samples, and input polling). Because serialization is a first-class ABI requirement, every Libretro core automatically gains save states, rewind, and netplay rollback.
- **W3C WebAssembly Core Specification (source S5):** Defines a compact, memory-safe, deterministic stack-machine bytecode with explicit host imports/exports and isolated linear memory — providing a language-neutral compilation target when fixed-capability guests are written outside Roc.

## 4. Stress-testing ID's Track D capability machinery (`F21`)

- **Inference for ID:** Modeling a fantasy-console profile as a Track D capability bundle (`Framebuffer(160x160, 4col)` + `Gamepad(4)` + `ToneSynth(4ch)` + `SaveSlot(1KiB)` + `Step60Hz`) validates three core ID invariants at once:
  1. **Zero ambient authority:** The guest cannot touch the host filesystem, wall-clock, or network.
  2. **First-class snapshot serialization:** Adding `retro_serialize`-style state checkpoints enables instant Track I time-travel rewind and rollback netplay.
  3. **Honest platform lowering:** Pre-flight negotiation immediately tells a text-only terminal client whether a `160x160` framebuffer requires Kitty Graphics Protocol or degrades to Braille/Unicode tiles.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** WASM-4 Documentation — _Memory Map Reference_: <https://wasm4.org/docs/reference/memory>
- **S2:** TIC-80 — _Tiny Computer Repository & Specifications_: <https://github.com/nesbox/TIC-80>
- **S3:** Hundred Rabbits — _Varvara System & Device Ports (Uxn)_: <https://wiki.xxiivv.com/site/varvara.html>
- **S4:** Libretro / RetroArch — _Frontend & Core ABI Reference Repository_: <https://github.com/libretro/RetroArch>
- **S5:** W3C — _WebAssembly Core Specification_: <https://webassembly.github.io/spec/core/>
  | Host System | Execution Model | Display & Memory Envelope | I/O & Persistence Surface | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **WASM-4** | WebAssembly (`wasm32`) guest | `160x160` 4-color framebuffer; `64 KiB` linear RAM (`0x0000`–`0xFFFF`) | Memory-mapped gamepad/mouse registers, 4-channel tone synth, `1024 B` persistent disk save (`diskr`/`diskw`) | S1 |
  | **TIC-80** | Multi-language fantasy computer (Lua/JS/Wasm/etc.) | `240x136` 16-color display; bank-switched RAM/VRAM/sprites/map | 4-channel chiptune audio, 4 gamepads + mouse/keyboard, cartridge-embedded persistent memory | S2 |
  | **Uxn / Varvara** | 8-bit dual-stack VM (`256`-byte stacks, `64 KiB` RAM) | Vector-driven pixel/sprite `Screen` device | 16 standardized 16-byte device ports (`System`, `Console`, `Screen`, `Audio`, `Controller`, `Mouse`, `File`, `Datetime`) | S3 |
- **S1:** WASM-4 Documentation — _Memory Map Reference_: <https://wasm4.org/docs/reference/memory>
- **S2:** TIC-80 — _Tiny Computer Repository & Specifications_: <https://github.com/nesbox/TIC-80>
- **S3:** Hundred Rabbits — _Varvara System & Device Ports (Uxn)_: <https://wiki.xxiivv.com/site/varvara.html>
- **S4:** Libretro / RetroArch — _Frontend & Core ABI Reference Repository_: <https://github.com/libretro/RetroArch>
- **S5:** W3C — _WebAssembly Core Specification_: <https://webassembly.github.io/spec/core/>

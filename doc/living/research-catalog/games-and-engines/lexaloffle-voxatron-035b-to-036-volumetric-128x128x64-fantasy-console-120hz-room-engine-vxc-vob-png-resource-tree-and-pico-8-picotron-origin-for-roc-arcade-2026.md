# Lexaloffle Voxatron (`0.3.5b`–`0.3.6`): 128×128×64 Volumetric Fantasy Console, 120 Hz Room Engine, `.vxc.png`/`.vob.png` Resource Trees & Origin of PICO-8 / Picotron for ROC Arcade

- **Catalog lane**: Games & Engines (Lane 1)
- **Batch**: `research-library-lane1-b205-v1`
- **Status**: `r2` deep-dive reference (verified against Lexaloffle's Voxatron Designer User Manual `0.3.5b`, Voxatron FAQ, BBS release threads, and PICO-8 origin documentation as of December 2026)
- **Scope**: **Lexaloffle Voxatron (`0.3.5b`–`0.3.6`)** — `128×128×64` volumetric voxel display, 120 Hz room-oriented simulation, dual global `definition_id` / `instance_id` Resource Tree, `.vxc.png` cartridges & `.vob.png` object banks, modular synth, and its historical role birthing [PICO-8](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md) and [Picotron](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md), contrasted against [picoCAD 2](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md), [TIC-80](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md), and [WASM-4 / Firefly Zero](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

**Voxatron** (created by Joseph "zep" White / Lexaloffle Games, started 2010) is a **volumetric fantasy console** built around a fixed **`128×128×64` voxel cube display** where every game world, actor, inventory, and menu is rendered strictly inside the 3D voxel buffer ([Voxatron Designer User Manual `0.3.5b`](https://www.lexaloffle.com/vox_manual.html); [Voxatron FAQ](https://www.lexaloffle.com/voxatron.php?page=faq)). Historically, Voxatron is the **direct progenitor of the fantasy console movement**: **PICO-8** began in 2012 as an effort to add scripting to Voxatron, and zep specifically chose **`128×128`** for PICO-8 so it would fit cleanly into a single horizontal slice of Voxatron's `128×128×64` display; similarly, Voxatron's unified "pod" resource-tree design evolved into **Picotron's** `.pod` filesystem ([PICO-8 Fanzine](https://www.scribd.com/document/370664807/picozine-1-1)).

For **ROC Arcade (`#28437`)** and `developing-today/code`:

1. **Do NOT build on Voxatron as a runtime dependency**: It is a closed-source commercial alpha (`0.3.5b`–`0.3.6`) with a narrow room-oriented Smash-TV/action-adventure core and long release pauses compared to open-source MIT engines or our own Roc/Wasm host.
2. **Adopt three standout architectural patterns into ROC Arcade (`#28437`)**:
   - **Dual Global Integer IDs (`definition_id` vs. `instance_id`)** for deterministic cross-room state references without pointer graphs.
   - **Shareable Partial Object Banks (`.vob.png`) alongside Full Cartridges (`.vxc.png`)** so creators can distribute reusable sprites, props, and sound packs using the exact same container format as games.
   - **Strict Single-Display Rendering Contract** (all UI, menus, and gameplay drawn inside the same virtual display buffer) so replays, shaders, and XR/handheld outputs never desynchronize from external OS chrome.

---

## 2. Core Technical Architecture

### 2.1 Volumetric Display (`128×128×64`) & 120 Hz Room Simulation

- **Holographic Diorama Model**: Rather than a free-camera polygon engine, Voxatron simulates a `128×128×64` block of illuminated voxel cubes sitting on a tabletop, projected onto 2D screens with filtered per-voxel shadowmaps ([Voxatron FAQ](https://www.lexaloffle.com/voxatron.php?page=faq)).
- **120 Hz Fixed Simulation Tick**: World logic computes at **120 frames per second** (e.g., a jump period of `240` ticks equals one jump every 2 seconds) ([Voxatron Manual](https://www.lexaloffle.com/vox_manual.html)).
- **Single-Room Execution Boundary**: Voxatron is explicitly **room-oriented**—only one room is shown or simulated at a time. Cross-room puzzles (e.g., flipping a switch in Room A to open a door in Room B) work cleanly because every **object definition** in the Resource Tree and every **object instance** in the world has a cartridge-wide unique integer ID (`definition_id` vs. `instance_id`) ([Voxatron Manual](https://www.lexaloffle.com/vox_manual.html)).

### 2.2 Resource Tree, `.vxc.png` Cartridges, `.vob.png` Banks & Audio

- **Unified Resource Tree**: Props (static voxel models), animations (folders of frame props), actors (folders of animations + emitters + modifiers), rooms, music, sound, and Lua scripts live in one browsable tree.
- **Dual PNG Container Formats**:
  - **`.vxc.png`** (_Voxatron Cartridge_): Saves the entire Resource Tree as a playable steganographic PNG cartridge.
  - **`.vob.png`** (_Voxatron Object Bank_): Saves any partial subtree of objects/props/audio for drag-and-drop reuse across cartridges ([Voxatron Manual 0.x](https://www.lexaloffle.com/bbs/files/1/voxatron_manual_0.html)).
- **Interoperability & Audio**: Supports importing `.p8` PICO-8 cartridges, 2D `.png` files, and `.qb` (Qubicle Constructor) models, exporting merged-voxel `.pov` scenes, and generating audio through an embedded **modular synthesizer** (oscillator + filter modules) paired with a music pattern sequencer ([Voxatron Manual `0.3.5b`](https://www.lexaloffle.com/vox_manual.html); [Voxatron `0.3.3` Notes](https://www.lexaloffle.com/bbs/?tid=2904)).

---

## 3. Comparison Matrix: Voxatron vs. PICO-8, Picotron, TIC-80 & WASM-4

| System                          | Display & Paradigm                                 | Simulation / Runtime                                  | Cartridge & Asset Packaging                                   | License & Status             | Key Lesson for ROC Arcade (`#28437`)                                                                                                                                                             |
| :------------------------------ | :------------------------------------------------- | :---------------------------------------------------- | :------------------------------------------------------------ | :--------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Voxatron (`0.3.5b`–`0.3.6`)** | **`128×128×64` voxels** (room-oriented 3D diorama) | **120 Hz** tick, Lua scripting + actor/emitter engine | `.vxc.png` (full cart) + **`.vob.png`** (partial object bank) | Proprietary commercial alpha | Dual `definition_id`/`instance_id` + partial object-bank sharing                                                                                                                                 |
| **PICO-8 (`0.2.7`)**            | `128×128` 2D, 16 colors (1 slice of Voxatron)      | 30/60 Hz z8lua VM, 32 KB fixed memory                 | `.p8` / `.p8.png` + Splore BBS                                | Proprietary commercial       | Fixed memory map + instant BBS discovery ([sibling](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md))         |
| **Picotron (`0.3` beta)**       | `480×270` 2D workstation                           | Lua 5.4, 8 MIPS budget, userland OS                   | `.p64.png` (256 KB) + `.pod` FS                               | Proprietary commercial       | Explicit instruction budgets + `.pod` typed tree ([sibling](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md))        |
| **TIC-80 (`1.4.1`)**            | `240×136` 2D, 16 colors                            | Multi-language (Lua/JS/Wasm/etc.)                     | `.tic` / `.png`                                               | **MIT** (open source + Pro)  | Open MIT core + multi-backend portability ([sibling](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md))                          |
| **WASM-4**                      | `160×160` 2D, 4 colors                             | **Wasm32** 64 KB linear memory                        | `.wasm` cartridge                                             | **ISC** (open source)        | Byte-exact linear-memory snapshots & auto-rollback ([sibling](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)) |

---

## 4. Sources & References

1. [Lexaloffle — Voxatron Designer User Manual (`0.3.5b`)](https://www.lexaloffle.com/vox_manual.html) — Verified `128×128×64` volumetric display, 120 Hz world tick, room-oriented simulation, Resource Tree, dual `definition_id`/`instance_id` scheme, Lua scripting API, and `.p8`/`.png`/`.qb` support.
2. [Lexaloffle — Voxatron FAQ](https://www.lexaloffle.com/voxatron.php?page=faq) — Verified single-buffer 3D-only UI projection, filtered per-voxel shadowmaps, modular sound synthesizer, and Smash-TV/Robotron origin.
3. [Lexaloffle — Voxatron Manual (`0.x` Resource Tree & Formats)](https://www.lexaloffle.com/bbs/files/1/voxatron_manual_0.html) — Verified `.vxc.png` (Voxatron Cartridge) and `.vob.png` (Voxatron Object Bank) subtree persistence.
4. [Lexaloffle BBS — Voxatron `0.3.3` Release Notes](https://www.lexaloffle.com/bbs/?tid=2904) — Verified music pattern sequencer, `.pov` merged-voxel exporter, and emitter/trigger evolution.
5. [PICO-8 Fanzine Issue 1 (zep Origin Interview)](https://www.scribd.com/document/370664807/picozine-1-1) — Verified how Voxatron (`2010`) and Lexaloffle's "pod" editor directly spawned PICO-8 (`2012`, `128×128` matching one slice of Voxatron).

### Related Sibling Catalog References

- [PICO-8 `0.2.6`–`0.2.7` (2024–2026): z8lua, Untrusted Cart Security & Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
- [Picotron `0.2`–`0.3` Beta (2026): `.pod` Filesystem, PFX6416 Synth & 8 MIPS Budget](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
- [picoCAD 2 (Mar 2026) & Low-Poly Fantasy 3D Asset Pipelines](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md)
- [TIC-80 `1.2`–`1.4.1`: Multi-Backend Metal, Tanmatsu & MIT Pro Model](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md)
- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles & Built-In Rollback](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)

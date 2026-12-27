# Decker (`v1.71`, 2025–2026): MIT HyperCard-Inspired Fantasy Platform, `Lil` Array/Table Language, `Lilt` Headless CLI, Git-Friendly `.deck` / Single-File `.html` `LOVE` Cartridges, and Dirty-Rect Lessons for ROC Arcade & `id`

- **Catalog Lane**: Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Active Reference Deep-Dive (Verified December 26, 2026)
- **Tracking**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **License**: **MIT** (permissive; `JohnEarnest/Decker` `v1.71`, released September 27, 2026; dual native C/SDL2 and pure-JS Web-Decker runtimes).

## Executive Summary

**Decker** (created by John Earnest at [Beyond Loom](https://beyondloom.com/decker/)) is an MIT-licensed, HyperCard-inspired multimedia platform, painting tool, relational database, and 1-bit fantasy game engine with an active twice-yearly game-jam community (July and December, including Deck-Month December 2026; ~300 Decker projects on itch.io and a dedicated IFDB Awards category) ([Decker — Beyond Loom](https://beyondloom.com/decker/); [inkventure post-v1-ideas.md](https://github.com/yciabaud/inkventure/blob/main/docs/post-v1-ideas.md)).

While most fantasy consoles (PICO-8, TIC-80, WASM-4) target imperative 60 Hz sprite loops backed by opaque binary or PNG-steganography cartridges, Decker proves a complementary architecture that maps directly onto both **ROC Arcade (`#28437`)** and **`id` interactive documents**:

1. **Git-friendly plain-text `.deck` + self-contained single-file `.html` cartridges**: Decks serialize to a documented, line-oriented text format (`docs/format.md`) that diffs cleanly in Git, and export to a **single standalone `.html` file** embedding the raw deck inside a `<script language="decker">` block so any compatible viewer or `Lilt` CLI script can extract, inspect, remix, or run it without lock-in ([Decker File Format](https://beyondloom.com/decker/format.html); [inkventure](https://github.com/yciabaud/inkventure/blob/main/docs/post-v1-ideas.md)).
2. **Dual native C/SDL2 + pure-JS web runtimes (zero Wasm)**: Native Decker runs on macOS, BSD, Linux, Haiku, and Windows alongside **`Lilt`** (a POSIX C headless CLI), while Web-Decker is pure ES2015-compatible JavaScript (`js/lil.js` 191 KB + `js/decker.js` 230 KB; ~127 KB gzipped including the full editor) ([Decker](https://beyondloom.com/decker/); [Lilt Manual](https://beyondloom.com/decker/lilt.html)).
3. **`Lil` — an 8-type array/table scripting language with explicit I/O `interface` boundaries**: `Lil` unifies imperative, functional, and APL/K-style vector/table programming (`extract`, `orderby`, `join`, `cross`) with opaque `interface` values for side effects—closely echoing Roc's pure-logic vs. host-effect separation ([Lil Manual](https://beyondloom.com/decker/lil.html)).
4. **Empirical low-power rendering failure mode**: An October 2026 e-ink/Kindle profiling spike (`inkventure`) revealed that stock Web-Decker's `sync()` recomputes all 175,104 pixels (`512x342`) on every `requestAnimationFrame` with no dirty-rect check, pegging CPU even on static cards—and showed that bundling the editor pushes the minified runtime above a 100 KiB lazy-chunk budget ([inkventure](https://github.com/yciabaud/inkventure/blob/main/docs/post-v1-ideas.md)).

## 1. Document & Cartridge Architecture (`.deck`, `.html`, `LOVE`)

Decker's file format is explicitly specified to enable independent viewers, remixers, and headless toolchains ([Decker File Format](https://beyondloom.com/decker/format.html)):

- **Line-oriented chunk grammar**: A `.deck` file consists of readable chunks such as `{deck} version:1 name:"..." size:[320,240] card:4`, `{script:ID}...{end}` (verbatim `Lil` code), `{module:ID}`, `{contraption:ID}` (reusable UI/game prototypes), and `{data}` (module key-value store).
- **`LOVE` serialization (JSON superset)**: Because JSON cannot round-trip arbitrary dictionary keys or distinguish columnar tables from objects without ambiguity, Decker defines **`LOVE`**, allowing arbitrary recursive keys, single-quoted strings (reducing escaping inside `Lil` string literals), and first-class `<col1:[...], col2:[...]>` tables, round-tripped in `Lil` via the `%J` format specifier ([Decker File Format](https://beyondloom.com/decker/format.html)).
- **Compact embedded media encodings**:
  - **Images (4 formats)**: `0` = packed 1-bit (8 pixels/byte); `1` = 8-bit pattern-indexed (supports 15 Hz animated patterns); `2` = RLE 8-bit `(pattern, run)` pairs; `3` = GIF89a-style LZW (`min code size 2..8`, without sub-block framing). Default canvas is `512x342` (configurable per deck) with 28 1-bit patterns and an optional 16-color palette (patterns `32..47`).
  - **Audio**: Format `0` = 8-bit signed **8 kHz mono PCM** samples (`sound` interface; clips >10s readable as raw `i8` sample arrays via `Lilt`).
  - **Binary data**: `DAT` records serialize `Lil` `array` interfaces (`u8`, `i8`, etc.).

## 2. `Lil` Language, `Lilt` Headless CLI & Standard Libraries

| Layer                           | Design Characteristics                                                                                                                                                                                                                                                                         | Relevance to ROC Arcade & `id`                                                                                                          |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **`Lil` Core Language**         | 8 value types (`number`, `string`, `list`, `dictionary`, `table`, `function`, `interface`, `nil`); uniform right-to-left precedence; built-in relational queries (`extract`, `orderby`, `join`, `cross`); `unless`/`fill` nil defaults ([Lil Manual](https://beyondloom.com/decker/lil.html)). | Demonstrates how tabular/relational primitives make inventories, dialog trees, and scoreboards one-liners instead of boilerplate loops. |
| **`interface` Effect Boundary** | System resources and I/O devices are exposed strictly as opaque `interface` values; reading/writing an `interface` is the sole side-effect boundary.                                                                                                                                           | Mirrors Roc's platform/task boundary and reinforces clean separation between deterministic game state and host I/O.                     |
| **`Lilt` Headless CLI**         | Standalone POSIX C binary reading/writing `.deck`, standalone `.html` bundles, GIF89a (single & animated), WAV, RFC-4180 CSV, and XML ([Lilt Manual](https://beyondloom.com/decker/lilt.html)).                                                                                                | Shows the value of a zero-GUI headless build/export CLI for CI cartridge packaging, sprite-sheet generation, and automated tests.       |
| **Ecosystem Libraries**         | `dfxr` (SFX synthesis), `path` (grid pathfinding), `zazz`/`ease` (animation), `dd`/`pt` (visual-novel modals/sprites), `WigglyKit`, `twee` (Twine import), `qr`, `pdf`, plus built-in gamepad demo ([Decker](https://beyondloom.com/decker/)).                                                 | Modular, single-file `Lil` modules embedded directly inside decks eliminate external package-manager rot.                               |

## 3. Performance, Failure Modes & Cross-Platform / Web / Low-Power Trade-Offs

- **Full-framebuffer `requestAnimationFrame` redraws**: Profiling Web-Decker (`v1.71`) on an e-ink Kindle browser (`inkventure`, Oct 10, 2026) showed stock `sync()` recomputes all 175k pixels every frame with no dirty-region check, pegging CPU on static screens and assuming 60 fps for transitions and 15 Hz animated patterns. Patching `sync()` to dirty-row diffing reduced idle static-card work to **0 ticks and 0 draws over 10 seconds**, though a card transition still took ~1.1–1.4 s (~450 ms tick + ~550 ms draw) on Kindle hardware ([inkventure](https://github.com/yciabaud/inkventure/blob/main/docs/post-v1-ideas.md)).
- **Player vs. editor bundle split**: Stock Web-Decker bundles the full authoring IDE inside every exported `.html` (~127 KB gz; ~107 KB gz minified after Kindle patching). While great for "view-source / remix-anywhere" culture, shipping the editor inside every web cartridge inflates cold-load budgets for read-only players and mobile/e-ink hosts.
- **No Wasm dependency**: Staying pure ES2015 JS (minus one `**` operator and two trailing commas) lets Web-Decker run in constrained or older webviews where Wasm/WebGPU are unavailable—at the cost of lower tight-loop arcade throughput compared to Wasm-4 or LittleJS.

## 4. Concrete Relevance & Design Lessons for ROC Arcade (`#28437`) and `id`

1. **Separate "player-only" and "authoring" web runtimes**: ROC Arcade web exports should strip editor/debugger chrome by default (keeping player chunks well under 100 KiB gz) while still supporting a lossless, documented cartridge-extraction tag (`<script type="application/x-roc-cart">`) so single-file `.html` exports remain inspectable and remixable.
2. **Dirty-rect / idle-sleep rendering for turn-based & card-based cartridges**: For non-60 Hz puzzle, narrative, and board games in ROC Arcade and `id`, expose an explicit `on_event` / dirty-row redraw contract rather than unconditionally repainting full framebuffers at 60 Hz—dramatically cutting mobile battery and e-ink/low-power CPU burn.
3. **Adopt a Git-diffable canonical text representation alongside binary packs**: Decker's `.deck` + `LOVE` design proves that small games and interactive `id` apps benefit enormously from a human-diffable, line-oriented source format paired with a headless CLI (`Lilt`-style) that compiles single-file `.html` or native bundles in CI.
4. **MIT license compatibility**: Unlike GPLv3+ engines (e.g., VPX, EasyRPG, Solarus), Decker is **MIT-licensed**, making its format specs, `dfxr` patterns, and `LOVE` serialization ideas cleanly compatible with `developing-today/code`.

## Related Catalog Entries

- [Picotron (`0.2`–`0.3` Beta, 2026): Fantasy Workstation, POD Filesystem, PFX6416 Synth, 8 MIPS Lua 5.4, and 256K PNG Cartridges](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
- [PICO-8 (`0.2.6`–`0.2.7`, 2024–2026): Z8Lua Preprocessor Removal, Untrusted Cart Security Patch, P8SCII Outlines, and Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
- [TIC-80 (`1.2`–`1.4.1`): Multi-Backend Metal, Tanmatsu, Libretro Save-State Gap, and MIT Pro Model for ROC Arcade](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md)
- [Uxn / Varvara 16-Bit Virtual Machine and ROM Ecosystem (2026)](./uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026.md)
- [Playdate SDK (`3.0`–`3.1.2`): Season Three and 1-Bit Crank Contract Refresh (2026)](./playdate-sdk-30-to-312-season-three-and-1bit-crank-contract-refresh-2026.md)
- [LittleJS (2025–2026): Zero-Dependency 2D/3D HTML5 Engine, 29 KB Tree-Shaken Bundles, Swept Physics, and Single-File Arcade](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)

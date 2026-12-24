# PICO-8 (`0.2.6`–`0.2.7`, 2024–2026): `z8lua` Preprocessor Removal, Untrusted-Cart Security Patch, P8SCII Outlines, and Splore Offline Prefetching

- **Tier**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Starter (`r1`)**: [PICO-8 Splore Cache Prefetching and Untrusted Cartridge Sandboxing for ROC Arcade](./starter-pico-8-splore-cache-prefetching-and-untrusted-cartridge-sandboxing-for-roc-arcade-2026.md)
- **Related Catalog Entries**:
  - [Picotron 0.2 to 0.3 Beta Fantasy Workstation](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [TIC-80 and Playdate Constrained Fantasy and Handheld Arcade Contracts](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md)
  - [WASM-4 64 KB WebAssembly Fantasy Console](./wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md)

## Executive Summary

**PICO-8** (Lexaloffle Games, Joseph White / `zep`) remains the canonical 128×128, 16-color fantasy console, with roughly **18,000+ published BBS cartridges** ([PICO-8 0.2.6 Release Notes](https://www.lexaloffle.com/bbs/?tid=140421)). Across **`0.2.6` / `0.2.6b`** (2024) and **`0.2.7`** (August 16, 2025, active through 2026 jams such as PICOJAM 2026), Lexaloffle focused on stabilizing the runtime ahead of the planned **`0.3` API freeze**, hardening local untrusted-cartridge security, modernizing the Lua parser via `z8lua`, and turning **Splore** into an offline-capable handheld cartridge browser ([PICO-8 0.2.7 Release Notes](https://www.lexaloffle.com/bbs/?tid=150992); [Lexaloffle Blog](https://www.lexaloffle.com/bbs/?uid=1)).

## Release Evolution (`0.2.6` → `0.2.7` → Pre-`0.3` Freeze)

| Release                | Date         | Architectural & Platform Changes                                                                                                                                                                                                                                                                                                                                                                  |
| :--------------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`0.2.6` / `0.2.6b`** | `2024-02-28` | Complete **preprocessor removal** via `z8lua` (modified Lua 5.2 parser directly handles `?` print and legacy `if ... do` quirks); **macOS Universal Binaries** (Apple Silicon + Intel, including exported games; macOS 10.8+ floor); `merge_joysticks` for handheld+docked play; `menuitem()` high-bit button-press filtering (`0x100`/`0x200`); Splore star-ranked search & BBS metadata mending |
| **`0.2.7`**            | `2025-08-16` | **Security patch for untrusted local cartridges**; **`rrect()` / `rrectfill()`** rounded rectangles (shared with Picotron/Voxatron); **P8SCII text outlines (`\^o` 8-neighbor bitmask) & underlines (`\^u`)**; **Splore background cart prefetching** (`max_prefetch_threads`) into a non-expiring `[CACHE]` directory; `fav:username` / `like:username` public BBS filters                       |

_Sources: [PICO-8 0.2.6 — Lexaloffle](https://www.lexaloffle.com/bbs/?tid=140421), [PICO-8 0.2.7 — Lexaloffle](https://www.lexaloffle.com/bbs/?tid=150992)._

## Key Engineering Insights & Failure Modes

1. **Parser vs. Preprocessor Debt (`z8lua`)**:
   - Early PICO-8 versions relied on a text preprocessor to translate shorthand syntax (`?`, compound operators, single-line `if`) into Lua 5.2. Removing that preprocessor in `0.2.6` eliminated an entire class of token-mangling bugs, but revealed legacy BBS carts depending on accidental preprocessor quirks (like `do` instead of `then` in `if` statements or unclosed comments) — requiring automated BBS-wide syntax scans and targeted compatibility rules.
2. **Untrusted Cartridge Sandboxing (`0.2.7` Security Patch)**:
   - Even a tiny fantasy console becomes a real security boundary once players run arbitrary community cartridges locally via Splore or `.p8.png` downloads. `0.2.7` shipped a dedicated security patch for a vulnerability affecting untrusted carts running locally — underscoring that **memory-safe / capability-bounded cartridge execution** (like Wasm linear memory in [WASM-4](./wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md) or Roc's platform-capability model) is a Day-0 requirement, not a post-launch add-on.
3. **Offline-First Handheld Discovery (Splore Prefetching)**:
   - Dedicated Linux handhelds (RGB30, Miyoo Mini+, etc.) frequently lose Wi-Fi after leaving home. `0.2.7`'s background **cart prefetching** (`max_prefetch_threads`) + non-expiring `[CACHE]` listing lets users scroll Splore feeds on Wi-Fi, automatically cache cartridges in the background, and play offline later — with lazy metadata mending (`0.2.6`) on the next online boot.
4. **Input & UI Ergonomics on Constrained Hardware**:
   - `merge_joysticks 2` solves the handheld-docked-to-TV controller handoff problem seamlessly, while `menuitem(0x301, ...)` bitmasks prevent accidental LEFT/RIGHT presses from triggering destructive pause-menu actions (like "clear save data").
   - P8SCII `\^o` 8-neighbor bitmask outlines (`0x01`–`0x80`) let developers render crisp outlined pixel text in a single `print` call instead of 5–9 redundant draw calls, saving precious CPU cycles on a fixed-budget console.

## Fantasy Console Contract Comparison

| System                  | Display & Constraints                         | Language / Runtime                      | Distribution & Discovery                           | License / Openness                                 |
| :---------------------- | :-------------------------------------------- | :-------------------------------------- | :------------------------------------------------- | :------------------------------------------------- |
| **PICO-8 `0.2.7`**      | 128×128, 16 colors, 32 KB `.p8.png`           | Modified Lua 5.2 (`z8lua`)              | Integrated Splore BBS + offline `[CACHE]` prefetch | Proprietary commercial runtime (open cart sharing) |
| **Picotron `0.3` Beta** | 480×270, 64 colors, 256 KB `.p64.png`, 8 MIPS | Lua 5.4 + userland OS + POD             | Integrated BBS + workstation tooling               | Proprietary commercial runtime                     |
| **TIC-80**              | 240×136, 16 colors                            | Lua / JS / Wasm / Wren / Ruby           | Website + `.tic`/`.png` carts                      | MIT open source                                    |
| **WASM-4**              | 160×160, 4 colors, 64 KB linear RAM           | Any Wasm32 language (Rust, Zig, Roc, C) | Static `.wasm` + browser/native runtime            | ISC open source                                    |

_Cross-reference: See [Picotron 0.2–0.3 Beta](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md), [TIC-80 & Playdate](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md), and [WASM-4](./wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md)._

## Concrete Relevance to ROC Arcade Catalog (`#28437`)

- **API Freeze & Automated Corpus Testing**: Follow PICO-8's discipline of running automated corpus-wide checks across all catalog cartridges before any host/compiler syntax or ABI change, and aim for a versioned, frozen `v1` ROC Arcade host ABI.
- **Offline Cache Surfing**: Implement Splore-style background cartridge prefetching (Service Worker / Cache Storage on Web, local R2 mirror cache on Android/desktop) so a ROC Arcade launcher works reliably offline on handhelds and phones.
- **Capability Sandboxing**: Treat every catalog cartridge as untrusted code by default; Roc's pure-functional host-effect separation plus Wasm sandboxing avoids native-C VM escape classes like PICO-8 `0.2.7` had to patch.

## Primary Sources

- [PICO-8 0.2.7 Release Announcement — Lexaloffle Games (Aug 16, 2025)](https://www.lexaloffle.com/bbs/?tid=150992)
- [PICO-8 0.2.6 Release Announcement — Lexaloffle Games (Feb 28, 2024)](https://www.lexaloffle.com/bbs/?tid=140421)
- [Lexaloffle Official Blog (`zep`)](https://www.lexaloffle.com/bbs/?uid=1)

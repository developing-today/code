---
slug: ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026
title: "Ruffle (Nov 2026 Stable Releases Milestone): Rust + WebAssembly Flash Game Runtime, AVM1 99% / AVM2 82% API Coverage, ruffle_scanner Corpus CI & Tracy Profiling"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - ruffle-scanner-corpus-testing-and-tracy-harness-for-roc-arcade.md
  - mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md
---

# `Ruffle` (Nov 2026 Stable Releases Milestone): Rust + WebAssembly Flash Game Runtime, `AVM1` `99%` / `AVM2` `82%` API Coverage, `ruffle_scanner` Corpus CI & `Tracy` Profiling

## Summary

**`Ruffle`** (`github.com/ruffle-rs/ruffle`, dual `MIT`/`Apache-2.0`) is the flagship production proof that a **Rust + WebAssembly** game preservation runtime can safely replace an unsafe legacy C++ plugin across web, desktop, and mobile. On **November 4, 2026**, Ruffle shipped **official stable releases** (defaulting `<script src="https://unpkg.com/@ruffle-rs/ruffle"></script>` off nightly builds), reaching **`99%` ActionScript 1/2 (`AVM1`) language** (`82%` API) and **`90%` ActionScript 3 (`AVM2`) language** (`82%` API) coverage across `2,329` merged PRs and `1,922` new automated tests.

## Architecture & Engineering Patterns

- **Single Rust Core, Multi-Target Delivery**:
  - Compiles one memory-safe Rust core into `ruffle_desktop` (native GPU rendering with `render_debug_labels` for RenderDoc), browser **WebAssembly** (`@ruffle-rs/ruffle`), browser extensions, a separate `ruffle-android` app, and a WIP iOS app.
  - Eliminates Flash Player's historic memory-corruption attack surface by combining Rust ownership guarantees with Wasm browser sandboxing.
- **Text Rendering & Performance Engineering (2026)**:
  - Implemented lazy autosize bounds (`#18870`), reduced font re-measurement (`#23862`), added FreeType desktop device-font rasterization (`#24418`) and offscreen-canvas web device fonts (`#22254`), plus `AVM2` `TextField.styleSheet` (`#19143`).
- **Corpus-Scale Verification & Observability**:
  - **`ruffle_scanner`** (`cargo run --release --package=ruffle_scanner -- scan folder/ results.csv`) batch-parses real-world `.swf` archives and emits CSV regression reports—an ideal model for validating a large **`ROC Arcade` cartridge catalog**.
  - Built-in **Tracy** profiling feature flags (`--features tracy,tracy_images,tracy_avm`) instrument frame captures and VM execution in the same trace timeline.

## Design Trade-Offs & Failure Modes

- **Hardware Acceleration Dependency**: `ruffle.rs` warns that software-rendered browser contexts without GPU hardware acceleration degrade significantly—meaning web arcade shells must detect and surface missing GPU acceleration cleanly.
- **Mobile Maintenance Overhead**: `ruffle-android` lives in a separate repository outside the main stable release cadence and actively seeks maintainers, illustrating the cost of splitting mobile wrappers from the core workspace monorepo.

## Cross-Platform, Wasm & Android Implications

- Proves a single Rust core can serve desktop + Wasm seamlessly while highlighting that **Android packaging must stay first-class in the main repo CI** (avoiding `ruffle-android`'s separate-repo drift).

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` Catalog CI (#28437)**: Build **[a `ruffle_scanner`-style batch cartridge scanner + `Tracy` VM/frame profiling harness for `ROC Arcade`](ruffle-scanner-corpus-testing-and-tracy-harness-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Dual `MIT`/`Apache-2.0` license, Nov 4, 2026 stable-releases launch (`unpkg.com/@ruffle-rs/ruffle`), `AVM1` (`99%` language / `82%` API) and `AVM2` (`90%` language / `82%` API) compatibility figures, `2,329` PRs from `92` contributors, `3,379` closed issues, `1,922` new automated tests, `ruffle_scanner` CSV batch tool, `tracy`/`tracy_images`/`tracy_avm`/`render_debug_labels` Cargo features, FreeType/offscreen-canvas font updates, and separate `ruffle-android` repo status are verified directly from `ruffle.rs`, `ruffle.rs/compatibility`, `ruffle.rs/blog/2026/11/04/stable-releases-and-everything-else`, and `github.com/ruffle-rs/ruffle`.

## Primary Citations

- [Ruffle Blog — Stable Releases, API, Text & Everything Else (Nov 4, 2026)](https://ruffle.rs/blog/2026/11/04/stable-releases-and-everything-else)
- [Ruffle — Live ActionScript `AVM1` / `AVM2` Compatibility Tracker](https://ruffle.rs/compatibility)
- [GitHub — `ruffle-rs/ruffle` (`ruffle_desktop`, `ruffle_scanner`, `Tracy` Features, `ruffle-android`)](https://github.com/ruffle-rs/ruffle)
- [Ruffle — Official Homepage (`MIT`/`Apache-2.0`, Hardware Acceleration Notes)](https://ruffle.rs/)

---
slug: defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade
title: "Adopting Defold 1.12's 1.06 MB Wasm Size Budget & Idle Engine Throttling for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md
---

# Adopting `Defold 1.12`'s `1.06 MB` Wasm Size Budget & Idle Engine Throttling for `ROC Arcade`

## Executive Summary

Between **`Defold 1.12.0`** (January 12, 2026) and **`Defold 1.12.4`** (May 4, 2026), the Defold Foundation executed a disciplined modularization and binary-stripping campaign that shrunk an empty HTML5/Wasm engine build to **`1.06 MB`** while introducing input-woken idle throttling (`sys.set_engine_throttle`), `ASTC` HTML5 texture compression, core runtime `.ttf` font collections, experimental `WebGPU` backend fixes, and `mDNS/DNS-SD` local device debugging. For **`ROC Arcade`** (`#28437`) and **`Launchpad`**, Defold `1.12` serves as a concrete engineering blueprint—not necessarily a runtime replacement—demonstrating how to enforce a hard `< 1.5 MB` brotli-compressed Wasm ceiling in CI and eliminate idle 60 FPS battery drain on laptops and Android devices.

## History & Architectural Evolution (`1.12.0` → `1.12.4`)

1. **2025 Foundation & Modularization**: Defold's [2025 Retrospective](https://defold.com/2026/01/02/Defold-2025-Retrospective/) set two strategic pillars for 2026: migrating its graphics abstraction toward `WebGPU` and aggressively modularizing legacy C/C++ subsystems out of the core engine binary so HTML5 instant-play games stay competitive on mobile networks.
2. **`Defold 1.12.0` (January 12, 2026)**: Delivered the core runtime efficiency primitives ([Defold 1.12.0 Release Notes](https://defold.com/2026/01/12/Defold-1-12-0/)):
   - **`sys.set_engine_throttle(true, cooldown)` (`#8309`)**: Allows games and menus to skip update/render ticks after a configurable idle cooldown while waking immediately on pointer, keyboard, or touch input.
   - **Core Runtime Font Collections**: Dynamic `.ttf` loading and glyph prewarming (`font.add_font`, `font.prewarm_text`) without baking giant static bitmap atlases into every download.
   - **`ASTC` HTML5 Texture Compression (`#11416`)**: Cuts GPU VRAM and network transfer payloads on modern mobile/desktop browsers that expose `WEBGL_compressed_texture_astc`.
   - **Platform & Build Modernization**: Switched Apple audio to `AVAudio` and migrated the `bob.jar` build tool to Java 25 (vendor-reported ~17% faster project open, ~10% faster builds, ~5% lower RAM).
3. **`Defold 1.12.4` (May 4, 2026)**: Completed the HTML5 size-stripping pass ([Defold 1.12.4 Release Notes](https://defold.com/2026/05/04/Defold-1-12-4/)):
   - **Empty HTML5/Wasm Build → `1.06 MB`**: Achieved by stripping dead HTML5 code paths (`#12107`), removing `luasocket` from default HTML5 builds (`#12127`), and replacing `zlib` with **`miniz 3.1.0`** (`#12114`, `Zip 0.3.8`).
   - **Graphics & Discovery**: Raised per-draw texture units to `16` (`#11750`), fixed experimental `WebGPU` uniform-buffer handling (`#12110`), and replaced legacy SSDP/UPnP debug discovery with **`mDNS/DNS-SD`** (`#8570`/`#3660`).
   - **LiveUpdate Manifest Simplification (`#12032`)**: Removed LiveUpdate manifest signing keys (`--manifest-private-key` / `public.der`), validating resource archives strictly against engine version.

## Mechanics: Wasm Stripping & Idle-Frame State Machine

### How Defold Reaches `1.06 MB` (and How `ROC Arcade` Replicates It)

| Stripping Lever             | Defold `1.12.4` Implementation                               | `ROC Arcade` (`Rust`/`Roc` + Wasm) Equivalent                                                                   |
| :-------------------------- | :----------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- |
| **Dead Networking Removal** | Removed `luasocket` from HTML5 (`#12127`)                    | Feature-gate native TCP/UDP/QUIC crates out of `wasm32` targets; use browser `fetch`/`WebSocket`/`WebTransport` |
| **Minimal Compression**     | Replaced `zlib` with `miniz 3.1.0` (`#12114`)                | Use `miniz_oxide` or browser-native `DecompressionStream` instead of full `flate2`/C `zlib`                     |
| **Texture & Font Payloads** | `ASTC` HTML5 (`#11416`) + runtime `.ttf` `font.prewarm_text` | Compress sprites to `BasisU`/`ASTC`/`WebP`; subset fonts or use canvas/SDF glyph caches                         |
| **Dead Code Elimination**   | HTML5-specific stripping (`#12107`)                          | `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `wasm-opt -Oz --strip-debug`          |
| **CI Size Gate**            | Track empty HTML5 bundle (`1.06 MB`)                         | Enforce `< 1.5 MB` brotli-compressed shell ceiling in CI via `twiggy` + `bloaty` diff comments                  |

### Input-Woken Idle Throttling (`sys.set_engine_throttle`)

A naive `requestAnimationFrame` loop burns 60–120 FPS of CPU, GPU, and battery even when the player is staring at a static arcade catalog menu, pause screen, or turn-based board. Defold's `sys.set_engine_throttle(true, cooldown)` models a clean two-state loop:

1. **Active State**: Full tick + render rate while animations, physics, or audio visualizers run, or for `cooldown` seconds after the last user input event.
2. **Throttled / Idle State**: Once `cooldown` elapses with no pending animations, the loop suspends render/update submissions (or drops to a low-frequency heartbeat) and registers an immediate wake trigger on `pointerdown`, `pointermove` (when hover-sensitive), `keydown`, `gamepad`, or network state arrival.

For `ROC Arcade`, adopting this exact state machine in the catalog browser shell and turn-based games (chess, puzzles, card games) prevents laptop fans from spinning up on idle tabs and extends Android handheld battery life without adding perceptible input latency on wake.

## Trade-offs, Failure Modes & Cross-Platform / Android Implications

- **LiveUpdate Signing Removal (`#12032`) Security Trade-off**: Dropping cryptographic manifest signing (`public.der`) simplifies build pipelines for trusted first-party CDNs over HTTPS, but weakens defense-in-depth if game assets are cached on untrusted mirrors or peer-to-peer relays. For `id` and `ROC Arcade`, where content-addressed assets may travel over `iroh` P2P links, **retain BLAKE3 content hashing / Ed25519 manifest signatures** rather than copying Defold's engine-version-only validation.
- **Idle-Throttle Wake Bugs**: Over-aggressive throttling breaks CSS/shader idle animations, background network heartbeats, or delayed audio fade-outs if developers forget to mark active tweens or incoming rollback packets as wake sources. Require an explicit `keep_awake_reasons` bitmask (active animation, audio tail, netplay session, countdown timer) before entering idle sleep.
- **WebGPU Fragmentation & Fallback**: Defold's `WebGPU` backend remains experimental (`#12110`) because Safari/iOS, older Android WebViews, and Linux browser configurations still exhibit driver-specific uniform-buffer and adapter quirks. `ROC Arcade` must treat `WebGL2` (or Canvas 2D for pure 2D titles) as the universal baseline with `WebGPU` as an opt-in progressive tier.
- **mDNS/DNS-SD vs. Corporate/Android Networks**: Replacing SSDP/UPnP with `mDNS/DNS-SD` (`#8570`) improves macOS/Linux/iOS local discovery and aligns with standard zero-conf tooling, though multicast DNS is still blocked on isolated guest Wi-Fi networks—requiring a manual IP/port fallback for Android device debugging.

## Relevance to `ROC Arcade`, `Launchpad`, `id`, `Super`, and `Fleet`

- **`ROC Arcade` (`#28437`)**:
  - **Hard CI Wasm Budget**: Gate the `ROC Arcade` browser shell at `< 1.5 MB` brotli-compressed (targeting Defold's `1.06 MB` discipline) and fail PRs that pull in un-gated networking, regex, or full Unicode tables.
  - **Battery-Safe Catalog & Turn-Based Loop**: Implement a `set_engine_throttle(enabled, cooldown_ms)` hook in the arcade shell so the 298-game catalog lobby and turn-based titles drop to ~0% GPU usage when idle and wake on the first input event.
- **`Launchpad` & `Super`**: Apply the same `mDNS/DNS-SD` local discovery pattern (with manual fallback) for LAN preview servers and companion mobile testing.
- **`id` & `Fleet`**: Distribute `ROC Arcade` Wasm shells and `ASTC`/compressed asset packs via `id`'s BLAKE3-verified blobs and `Fleet` edge caches, preserving cryptographic integrity that Defold `1.12.4` traded away in `#12032`.

## Epistemic Separation

### Verified Facts

- `Defold 1.12.0` (January 12, 2026) introduced `sys.set_engine_throttle(true, cooldown)` (`#8309`), core runtime `.ttf` Font Collections (`font.add_font`, `font.prewarm_text`), `ASTC` HTML5 texture compression (`#11416`), `AVAudio` on Apple, and Java 25 for `bob.jar` ([Defold 1.12.0 Release Notes](https://defold.com/2026/01/12/Defold-1-12-0/)).
- `Defold 1.12.4` (May 4, 2026) reduced an empty HTML5/Wasm build to `1.06 MB` via HTML5 code stripping (`#12107`), removing `luasocket` from HTML5 (`#12127`), and replacing `zlib` with `miniz 3.1.0` (`#12114`, `Zip 0.3.8`), while adding `16` texture units per draw (`#11750`), an experimental `WebGPU` uniform-buffer fix (`#12110`), `mDNS/DNS-SD` debug discovery (`#8570`/`#3660`), and removing LiveUpdate manifest signing keys (`#12032`) ([Defold 1.12.4 Release Notes](https://defold.com/2026/05/04/Defold-1-12-4/)).

### Vendor Claims

- Defold reported that the Java 25 migration for `bob.jar` in `1.12.0` yielded approximately 17% faster project opening, 10% faster builds, and 5% lower memory usage ([Defold 1.12.0 Release Notes](https://defold.com/2026/01/12/Defold-1-12-0/)).

### Speculation & Open Questions

- Whether a `Roc` + Rust Wasm shell for `ROC Arcade` can hit `< 1.0 MB` brotli-compressed (beating Defold's `1.06 MB`) once `wgpu`/WebGL2 bindings and font rendering are included needs empirical measurement in a minimal prototype build.
- Quantifying real-world Android/laptop battery savings from `cooldown = 500 ms` vs. `2000 ms` idle throttling in the `ROC Arcade` catalog lobby remains to be benchmarked once the shell exists.

## Companion Deep Dive

- [Defold 1.12 (2026): 1.06 MB Wasm HTML5 Builds, WebGPU Backend, Engine Throttling, Font Collections, and mDNS Debugging](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)

## Primary Citations

- [Defold — `Defold 1.12.4` Release Notes (May 4, 2026)](https://defold.com/2026/05/04/Defold-1-12-4/)
- [Defold — `Defold 1.12.0` Release Notes (January 12, 2026)](https://defold.com/2026/01/12/Defold-1-12-0/)
- [Defold — 2025 Retrospective (January 2, 2026)](https://defold.com/2026/01/02/Defold-2025-Retrospective/)

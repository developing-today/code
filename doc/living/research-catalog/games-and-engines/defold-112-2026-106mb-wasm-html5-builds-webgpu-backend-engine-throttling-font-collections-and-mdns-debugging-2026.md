---
slug: defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026
title: "Defold 1.12 (Jan–May 2026): 1.06 MB HTML5/Wasm Empty Builds, Experimental WebGPU Backend, Engine Throttling API, Font Collections & mDNS Debugging"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md
  - ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md
---

# `Defold 1.12` (Jan–May 2026): `1.06 MB` HTML5/Wasm Empty Builds, Experimental `WebGPU` Backend, Engine Throttling API, Font Collections & `mDNS` Debugging

## Summary

While mainstream engines routinely ship 15–40 MB web exports, **`Defold`** (`1.12.0` Jan 12, 2026 -> `1.12.4` May 4, 2026) pushed its empty **HTML5/WebAssembly build down to `1.06 MB`**—proving how aggressively modular C++/Lua engines can achieve instant browser startup. Across 2025–2026, Defold also added an optional **`WebGPU`** HTML5 graphics backend, **`sys.set_engine_throttle`** for zero-waste idle frames, core runtime `.ttf` **Font Collections**, `16` texture units per draw, `AVAudio` on Apple platforms, and **`mDNS`/Bonjour** local debug discovery.

## Architecture & Key Capabilities

- **Sub-`1.1 MB` WebAssembly Discipline (`1.12.4`, May 4, 2026)**:
  - Stripped unused HTML5 code (`#12107`), removed unsupported `luasocket` code from web builds (`#12127`), and replaced `zlib` with **`miniz 3.1.0`** (`#12114`) to eliminate duplicate compression code—bringing an empty HTML5 project to **`1.06 MB`**.
  - Maximized **`ASTC`** compressed textures in HTML5 bundles (`#11416`) and added frustum hash caching + text-layout caching (`#8088`, `#12136`).
- **`WebGPU`, Engine Throttling & Font Collections (`1.12.0`–`1.12.4`)**:
  - **Experimental `WebGPU` Backend**: Selectable via project settings or app manifest for HTML5 builds (with `1.12.4` uniform-buffer fixes `#12110` and `16` texture units per draw `#11750`).
  - **`sys.set_engine_throttle(true, cooldown)` (`#8309`)**: Skips update and render ticks completely once idle, waking immediately on any user input—ideal for arcade menus, puzzle/turn-based titles, and battery-conscious mobile/laptop shells.
  - **Core Runtime Fonts**: Moved `extension-font` into core (`font.add_font`, `font.prewarm_text`) so `.ttf` files attach dynamically per locale with async glyph-cache prewarming.
  - **Tooling & Discovery**: `bob.jar` CI pipeline upgraded to **Java 25** (cutting large-project open time `17%`, build time `10%`, and editor RAM `5%`), while debug target discovery moved from SSDP/UPnP to **mDNS/Bonjour**.

## Design Trade-Offs & Failure Modes

- **LiveUpdate Signing Removal**: `1.12.4` deprecated legacy LiveUpdate APIs and dropped `--manifest-private-key`/`public.der` verification (checking only engine version), meaning teams needing cryptographic asset integrity must verify hashes at their own CDN/manifest layer.
- **Lua Ecosystem vs. Rust/Roc**: Scripting in Lua/LuaJIT gives tiny Wasm payloads and fast iteration, but lacks Rust/Roc's compile-time type safety without external transpilers (e.g., Teal/TypeScript-to-Lua).

## Cross-Platform, Wasm & Android Implications

- `1.06 MB` empty HTML5 builds set a concrete **size ceiling benchmark** for `ROC Arcade` (#28437) web shells and `Launchpad` instant-play previews, while `sys.set_engine_throttle` is an easy win for `id`/`Super` UI-heavy desktop/Android screens.

## Concrete Relevance to `developing-today/code`

- **Instant-Load Browser Shells**: Adopt **[`Defold`'s `1.06 MB` Wasm stripping discipline and `set_engine_throttle` idle-frame pattern for `ROC Arcade` & `Launchpad`](defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Defold 1.12.0` (Jan 12, 2026: `sys.set_engine_throttle`, core runtime font APIs + `prewarm_text`, `ASTC` HTML5 fix, `AVAudio` iOS/macOS, `bob.jar` Java 25 migration), `Defold 1.12.4` (May 4, 2026: `1.06 MB` empty HTML5 build, `miniz 3.1.0` replacing `zlib`, `luasocket` stripped from HTML5, `16` texture units, `WebGPU` uniform buffer fix `#12110`, mDNS/Bonjour debug discovery, LiveUpdate signing removal), and experimental `WebGPU` backend are verified directly from `defold.com`.
- **Vendor Claims**: Large-project editor speedups (`17%` open, `10%` build, `5%` RAM; `6%` load in `1.12.4`) are reported on Defold's internal benchmark projects and will vary by project composition.

## Primary Citations

- [Defold — `Defold 1.12.4` Release Notes (May 4, 2026: `1.06 MB` HTML5, `miniz`, `WebGPU`, `mDNS`)](https://defold.com/2026/05/04/Defold-1-12-4/)
- [Defold — `Defold 1.12.0` Release Notes (Jan 12, 2026: `set_engine_throttle`, Font Collections, Java 25)](https://defold.com/2026/01/12/Defold-1-12-0/)
- [Defold — 2025 Year in Review (Jan 2, 2026: `WebGPU` Backend & Modularization)](https://defold.com/2026/01/02/Defold-2025-Retrospective/)

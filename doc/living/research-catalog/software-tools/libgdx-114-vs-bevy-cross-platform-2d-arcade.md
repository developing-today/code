# Cross-Platform Open-Source 2D/3D Frameworks (2026): libGDX 1.14.2 vs. Bevy 0.17+ vs. Defold

- **Slug**: `libgdx-114-vs-bevy-cross-platform-2d-arcade`
- **Category**: `software-tools`
- **Lane**: `lane-1 (games-and-engines)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [Mobile & Browser WebGPU Arcade Distribution (2026)](../topics-concepts/mobile-webgpu-browser-arcade-distribution-2026.md)
  - [KTX2 + Basis Universal Web Arcade Asset Budgets](../topics-concepts/ktx2-basis-universal-web-arcade-asset-budgets.md)
  - [Roc Programming Language](./roc.md)
  - [UX, Mobile Controls & Accessibility](../crosscutting/ux-mobile-accessibility.md)
  - [ROC Arcade Catalog (`doc/roc-arcade-program/STATUS.md`)](../../../roc-arcade-program/STATUS.md)

## 1. Executive Summary & Comparison Scope

When building royalty-free, long-lived 2D/3D arcade games across **Web (Wasm), Android, and Desktop**, open-source teams frequently weigh three distinct architectural lineages:

1. **libGDX (`v1.14.2`, June 2026)**: Battle-tested Java/Kotlin framework (public since 2012, Apache-2.0) built on OpenGL ES, Gradle, and Box2D/Bullet wrappers.
2. **Bevy (`v0.17+`, 2025–2026)**: Modern data-driven Rust ECS engine (public since 2020, MIT/Apache-2.0, backed by the Bevy Foundation) built on `wgpu`/WebGPU and parallel system scheduling.
3. **Defold**: Lightweight C++/Lua 2D/3D engine maintained by the Defold Foundation (modified Apache-2.0, zero royalties), renowned for tiny HTML5/Android bundles and one-click mobile exports.

## 2. Architectural & Operational Trade-offs (2026)

| Dimension                | libGDX (`1.14.2`, Jun 2026)                                          | Bevy (`0.17+`, 2026)                                                              | Defold (2026)                                  |
| :----------------------- | :------------------------------------------------------------------- | :-------------------------------------------------------------------------------- | :--------------------------------------------- |
| **Language & Paradigm**  | Java / Kotlin (imperative OOP + optional Ashley ECS)                 | Rust (pure data-driven ECS; Required Components in 0.17+)                         | Lua scripting + C/C++ native extensions        |
| **Graphics Backend**     | OpenGL ES (mature, ubiquitous; no native WebGPU)                     | **`wgpu` (WebGPU, Vulkan, Metal, DX12)**                                          | Vulkan / OpenGL ES / WebGL                     |
| **API Stability**        | Very high (`1.x` since 2014; `1.14.0` Oct 2025 -> `1.14.2` Jun 2026) | **Breaking API changes ~every 3 months** (`0.x`, with migration guides)           | High (`1.x` semantic cadence)                  |
| **License & Governance** | Apache-2.0 (Patreon-funded CI/devices)                               | MIT / Apache-2.0 (**Bevy Foundation**)                                            | Modified Apache-2.0 (**Defold Foundation**)    |
| **Web & Android Export** | Android native (JVM/ART); Web via GWT/TeaVM (heavier ergonomics)     | First-class Rust -> Wasm + WebGPU; Android supported (heavier Rust compile setup) | Tiny HTML5 Wasm + one-click Android/iOS builds |
| **Console Support**      | Community / third-party                                              | None listed officially                                                            | Official Switch / PS4 / PS5 / Xbox partners    |

## 3. Failure Modes & Hidden Costs

- **Bevy's Quarterly Migration Tax**: Shipping a catalog of 20+ arcade games directly on Bevy `0.x` means paying a breaking-API upgrade tax every ~3 months across every game crate unless games are pinned to frozen toolchain snapshots or decoupled behind a thin engine-agnostic simulation layer (e.g., pure Roc or pure Rust state machine).
- **Rust Compile-Time Iteration Friction**: Without Bevy's recommended fast-compile setup (dynamic linking, `lld`/`mold`, Cranelift dev backend), incremental iteration on Rust game code lags behind Lua (Defold/Picotron) or Kotlin hot-reload (libGDX).
- **libGDX Web Ergonomics**: While libGDX shines on Android (native Gradle/JVM/Kotlin ecosystem, zero FFI glue), its browser story relies on GWT or community TeaVM transpilation and OpenGL ES -> WebGL mapping, missing out on modern WebGPU compute/render pipelines.
- **Engine Lock-In**: Even under MIT/Apache-2.0 licenses, game logic written directly against Bevy ECS queries or libGDX `SpriteBatch`/`Stage` APIs requires a rewrite to migrate; isolating core game rules in a pure functional or data-only module (like Roc) is the only real defense.

## 4. Cross-Platform, Wasm & Android Implications

- **Android-First Apps**: libGDX `1.14.2` remains the lowest-friction open-source choice for pure Kotlin/Android 2D games that also want desktop builds.
- **WebGPU-First + Rust Monorepo**: Bevy `0.17+` fits naturally into a Rust + Nix + Wasm monorepo (`developing-today/code`), especially when paired with WebGPU mobile reach (Android Chrome + iOS Safari 18.2).
- **Ultra-Tiny HTML5 Bundles**: Defold consistently produces smaller initial HTML5/Wasm payloads than Bevy out of the box when strict <2 MB mobile web budgets dominate.

## 5. Relevance to `developing-today/code` (ROC Arcade `#28437`, Roc, `Launchpad`)

- **Decouple ROC Arcade Game Logic from Host Engine**: Never couple `doc/roc-arcade-program/` game mechanics directly to Bevy `0.x` quarterly churn. Keep game state transitions pure in **Roc** (or deterministic fixed-step Rust/Wasm), treating Bevy/wgpu, Canvas 2D, or Android/Kotlin strictly as swappable thin host shells.
- **Engine Selection Heuristic**: Use thin custom `wgpu`/Canvas2D shells for lightweight ROC Arcade cartridges; reserve full Bevy `0.17+` for 3D or complex ECS prototypes where WebGPU render graphs and glTF pipelines justify the quarterly migration cost.

## 6. Primary Citations & Links

- [Bevy vs libGDX: Game Engines Comparison (FAUN.dev, 2026)](https://faun.dev/toolbox/bevy-vs-libgdx/)
- [WebGPU and the Return of Browser-Based Indie Games in 2026 (StraySpark Studio, Apr 2026)](https://www.strayspark.studio/blog/webgpu-browser-indie-games-2026)
- [Best Mobile Game Engines in 2026 — Defold, Godot, Unity (App Radar, Apr 2026)](https://appradar.com/blog/mobile-game-engines-development-platforms)

# `Fyrox 1.0` vs. `Bevy 0.20` & `Godot 4.7` for `ROC Arcade` Tooling

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)
  - [bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md](./bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md)
  - [bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md](./bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md)
  - [box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md](./box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md)

## Executive Summary

**`Fyrox 1.0.0`** (released in March 2026 after seven years of development) is the only mature, MIT-licensed, pure-Rust engine that ships a complete Unity/Godot-style visual editor (**`FyroxEd`**), dynamic plugin hot-reloading, and a headless multi-platform **`export-cli`** out of the box ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)). For **`ROC Arcade`** internal level-authoring and 3D scene-prototyping tools, Fyrox's editor-first ergonomics beat **Bevy 0.20** (which still relies on experimental Dioxus **Subsecond** hotpatching with strict single-binary/no-workspace limits) while keeping the codebase 100% Rust—unlike **Godot 4.7**, which requires GDScript/C# or GDExtension FFI glue. However, Fyrox's concentrated maintainer bus factor makes it best suited as an **optional internal authoring tool emitting portable scene/JSON assets**, not the mandatory runtime foundation for the 298-game `ROC Arcade` host.

## 1. Architecture, History & Evolution

- **Fyrox `1.0.0` (Editor-First Node Scene Graph in Rust)**: Begun in 2019 (formerly `rg3d`) and reaching `1.0.0` in March 2026 after `0.36`, Fyrox adopts a Godot/Unity-like **node-based scene graph** with built-in serialization, prefabs, animation blending, and `FyroxEd` visual editing ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/); [Parent Deep Dive](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)).
- **Bevy `0.20` (Code-First Archetype ECS in Rust)**: Prioritizes data-oriented ECS ergonomics, modular feature collections (`2d` / `3d`), and `wgpu` rendering, relying on external community tooling (`bevy_simple_subsecond_system` / Dioxus Subsecond) for live Rust code iteration while upstream editor/BSN workflows mature ([`bevy_simple_subsecond_system`](https://github.com/TheBevyFlock/bevy_simple_subsecond_system)).
- **Godot `4.7` (Mature C++ Scene Tree + GDScript / GDExtension)**: Offers the richest battle-tested 2D/3D visual editor, huge contributor base, and instant GDScript reload, at the expense of a C++ core, GDScript/C# scripting boundary, or Rust `godot-rust` GDExtension FFI maintenance.

## 2. Mechanics, Hot-Reloading & Export Pipelines

| Dimension                     | Fyrox `1.0.0`                                                | Bevy `0.20` + Subsecond                                                            | Godot `4.7`                                                   |
| :---------------------------- | :----------------------------------------------------------- | :--------------------------------------------------------------------------------- | :------------------------------------------------------------ |
| **Core Paradigm**             | Typed Node Scene Graph + Reflection (Rust)                   | Archetype ECS (Rust)                                                               | Node Scene Tree (C++ + GDScript / C# / GDExtension)           |
| **Visual Editor**             | Built-in native **`FyroxEd`**                                | None built-in (inspector/BSN ecosystem)                                            | Built-in mature **Godot Editor**                              |
| **Hot-Reload Mechanism**      | Dynamic plugin (`.so`/`.dll`) reload inside `FyroxEd`        | In-place assembly patching via `dx serve --hot-patch` (**Subsecond**)              | Instant GDScript reload; C#/GDExtension requires rebuild      |
| **Workspace / Cargo Support** | Multi-crate Cargo workspace (`game`, `editor`, `export-cli`) | **Single topmost binary only** (Subsecond does not support `lib.rs` or workspaces) | Godot project + optional external Cargo crate for GDExtension |
| **CLI Headless Export**       | Native `export-cli` (`pc`, `wasm`, `android`)                | Standard `cargo build` / `trunk` / `cargo-ndk` scripts                             | Native `godot --headless --export-release`                    |
| **License & Governance**      | MIT; concentrated lead-maintainer bus factor                 | MIT / Apache-2.0; broad Foundation/community                                       | MIT; Godot Foundation + large global contributor base         |

### Hot-Reload Reliability on Linux / Nix: Fyrox vs. Bevy + Subsecond

1. **Bevy + Subsecond (`dx serve --hot-patch`)**: Powered by Dioxus 0.7's Subsecond engine, Bevy hotpatching (`#[hot]`) modifies function machine code in place without restarting the process ([Dioxus 0.7 Hot-Reload Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/); [`bevy_simple_subsecond_system`](https://github.com/TheBevyFlock/bevy_simple_subsecond_system)). On Linux/Nix, however, it carries heavy toolchain and architectural constraints:
   - Requires **nightly Rust**, `mold`, `clang`, and `rustc-codegen-cranelift-preview`.
   - **No Cargo workspaces or `lib.rs`**: Subsecond only hotpatches the topmost binary crate, conflicting directly with multi-crate monorepos like `developing-today/code`.
   - **State & Type Fragility**: Changing `Component`/`Resource` field types triggers undefined behavior or failed World queries; `#[hot(rerun_on_hot_patch)]` and `hot_patch_signature` break systems using `MessageReader`, `Local`, or `Added`/`Changed`/`Spawned` filters; attaching a debugger generally fails; newly introduced runtime globals never run destructors.
2. **Fyrox `1.0` Dynamic Plugin Hot-Reloading**: Compiles game logic as a dynamic library (`cdylib`) reloaded by `FyroxEd`, serializing/deserializing reflected scene state across reloads. This works naturally inside a multi-crate Cargo workspace on stable Rust under Nix (given consistent `RUSTFLAGS` / `LD_LIBRARY_PATH`), though it reloads at full dynamic-link granularity (seconds per recompile) rather than Subsecond's sub-second assembly patch, and requires reflection-compatible state types.
3. **Godot `4.7`**: GDScript hot-reloads instantaneously with zero Rust/C++ link step, making pure level/UI layout iteration fastest—until game logic must be shared with a Rust `Roc` host.

### Fyrox `1.0` `export-cli` Pipeline

Fyrox `1.0.0` ships a dedicated `export-cli` package supporting `--target_platform <pc/wasm/android>` and `--build_target` (`wasm32-unknown-unknown`, `aarch64-linux-android`, `armv7-linux-androideabi`), plus:

- `--convert_assets` (enabled by default): converts ASCII scenes/UIs to compact binary shipping formats.
- `--enable_optimization` (enabled by default): applies release build optimizations.
- `--include_used_assets` (opt-in, default off): scans asset cross-links to prune dangling files, with an explicit caveat that manually code-loaded assets bypassing the resource manager will be dropped ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)).

## 3. Benchmarks, Sizing & Cross-Platform (Wasm / Android 16 KB) Implications

- **WebAssembly (`.wasm`)**: Both Fyrox (`wasm32-unknown-unknown`) and Bevy compile full Rust 3D/2D renderers into Wasm, typically yielding multi-megabyte release `.wasm` payloads (even after `wasm-opt -Oz` and Brotli) compared to ultra-lean 2D engines like Defold (~1–2 MB) or SDL3/Canvas hosts. Fyrox's `--convert_assets` and `--include_used_assets` trim asset bloat, but engine binary floor remains substantial for instant-load browser arcade cartridges.
- **Android 16 KB Page-Size Compliance (Nov 1, 2025 Google Play Mandate)**: Google Play enforces 16 KB ELF memory page alignment for all Android 15+ updates ([Godot 16 KB Policy Discussion](https://forum.godotengine.org/t/godot-and-google-play-policy-warning-about-16-kb-memory-page-size/120934)).
  - **Godot**: Native C++/GDScript export templates added 16 KB alignment earlier, whereas `.NET`/Mono exports broke on default `net8.0` until upgraded to `net9.0` ([Godot Issue #110262](https://github.com/godotengine/godot/issues/110262)).
  - **Fyrox & Bevy (Rust Android `.so`)**: Both compile via `aarch64-linux-android` and NDK `r27+`/`r29`; passing `-C link-arg=-Wl,-z,max-page-size=16384` ensures 16 KB ELF alignment for pure-Rust `.so` outputs, avoiding `.NET` runtime alignment pitfalls.
- **VRAM Efficiency**: Fyrox `1.0.0` specifically reduced VRAM consumption by replacing `rgba16f` with `rgb10a2` textures and fixed 2D debug rendering and collider shape-editing offsets ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)).

## 4. Failure Modes & Bus-Factor Risk Analysis

1. **Single-Maintainer Bus Factor (Fyrox)**: Although Fyrox has ~150 historical contributors, core architectural stewardship remains heavily concentrated around its creator. **Risk assessment for internal tooling**: If Fyrox is used _strictly as an internal level/scene authoring tool_ that exports clean, engine-agnostic JSON/glTF/RON data consumed by `ROC Arcade` runtimes, bus-factor risk is **low and bounded** (the pinned Nix flake continues running indefinitely even if upstream stalls). If adopted as the _shipping runtime_ for dozens of games, bus-factor risk becomes **high** (renderer, Android NDK, and WebGPU/WebGL maintenance would fall on our team).
2. **Subsecond Monorepo Friction (Bevy)**: Because Subsecond rejects `lib.rs` and Cargo workspaces ([`bevy_simple_subsecond_system`](https://github.com/TheBevyFlock/bevy_simple_subsecond_system)), adopting it inside `developing-today/code` requires awkward standalone scratch binaries that diverge from shared workspace crates.
3. **Asset Pruning Traps (Fyrox `export-cli`)**: Enabling `--include_used_assets` silently omits procedurally or string-path-loaded resources that bypass Fyrox's resource manager ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)).
4. **Dual-Language Split (Godot)**: Keeping game/tool logic in GDScript forces duplicating schemas, physics constants, or validation rules that already live in Rust for `Roc` and `id`.

## 5. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Fyrox `1.0.0` shipped after 7 years of development with `FyroxEd`, `export-cli` (`--target_platform pc|wasm|android`, `--convert_assets`, `--include_used_assets`, `--enable_optimization`), and `rgba16f` -> `rgb10a2` VRAM reductions ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)).
  - Bevy's Subsecond hotpatching (`bevy_simple_subsecond_system` / Dioxus 0.7 `dx serve --hotpatch`) requires nightly Rust + `mold` + `clang` + `rustc-codegen-cranelift-preview`, cannot hotpatch `lib.rs` or Cargo workspaces, breaks on `MessageReader`/`Local`/change-filter systems with rerun attributes, and does not run destructors for newly added globals ([`bevy_simple_subsecond_system`](https://github.com/TheBevyFlock/bevy_simple_subsecond_system); [Dioxus 0.7 Hot-Reload Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)).
  - Google Play's Android 15+ 16 KB memory page-size mandate took effect November 1, 2025, requiring 16 KB alignment across native `.so` binaries and exposing `net8.0` alignment gaps in Godot `.NET` exports ([Godot Issue #110262](https://github.com/godotengine/godot/issues/110262); [Godot Forum](https://forum.godotengine.org/t/godot-and-google-play-policy-warning-about-16-kb-memory-page-size/120934)).
- **Vendor / Author Claims**:
  - Fyrox's framing as "like Unity, but in Rust" with "low effort" 2D/3D creation is author positioning ([Fyrox 1.0.0 Release Post](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)).
  - Dioxus's description of Subsecond as "rarely issu[ing] full rebuilds" reflects Dioxus UI workflows more than large 3D ECS game workspaces ([Dioxus 0.7 Hot-Reload Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)).
- **Speculation / Open Validation**:
  - Exact stripped+Brotli `.wasm` and Android `aarch64-linux-android` 16 KB `.so` byte counts for a minimal `Fyrox 1.0.0` `export-cli` build have not yet been measured in our Nix sandbox (requires a dedicated benchmark task).

## 6. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` & `ROC Arcade` (298-Game Catalog & Tooling)**: **Keep Bevy 0.20 / SDL3 / lightweight 2D runtimes for shipping arcade cartridges**, and consider **`Fyrox 1.0` (`FyroxEd`) selectively for internal 3D level-authoring prototypes** where a pure-Rust visual editor that exports portable JSON/glTF scene data outweighs single-maintainer bus-factor risk. Avoid adopting Godot 4.7 purely for small internal Rust-adjacent tools unless a full multi-discipline 3D game team needs GDScript's rapid editor ecosystem.
- **`Launchpad` (Browser Arcade Delivery)**: Monitor `.wasm` payload budgets strictly—neither Fyrox nor Bevy should replace lightweight 2D web runtimes for instant-load `Launchpad` browser games until measured compressed `.wasm` sizes meet target load budgets.
- **`id`, `Super` & `Fleet`**: No runtime dependency on game engines; `Fleet` CI pipelines can build and cache Nix derivations for `FyroxEd` / `export-cli` or `cargo-ndk` 16 KB Android alignment checks when `ROC Arcade` 3D tools are active.

## Primary Citations

1. [Fyrox Blog — Fyrox Game Engine 1.0.0 Release & `export-cli` Documentation](https://fyrox.rs/blog/post/fyrox-game-engine-1-0-0/)
2. [daily.dev — The 7-Year Journey to Fyrox 1.0! (Apr 1, 2026)](https://daily.dev/posts/the-7-year-journey-to-fyrox-1-0--ixqpdltsn)
3. [TheBevyFlock/bevy_simple_subsecond_system — Bevy Subsecond Hotpatching Limitations (GitHub)](https://github.com/TheBevyFlock/bevy_simple_subsecond_system)
4. [Dioxus 0.7 Docs — Hot-Reload & Subsecond Rust Hotpatching Reference](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)
5. [Godot Engine Issue #110262 — Gradle Android `.NET` 16 KB Page Alignment (Sep 4, 2025)](https://github.com/godotengine/godot/issues/110262)
6. [Godot Forum — Google Play 16 KB Memory Page Size Policy Warning (Aug 30, 2025)](https://forum.godotengine.org/t/godot-and-google-play-policy-warning-about-16-kb-memory-page-size/120934)

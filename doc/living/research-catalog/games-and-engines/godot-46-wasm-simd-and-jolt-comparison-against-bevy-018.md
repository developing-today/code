---
slug: godot-46-wasm-simd-and-jolt-comparison-against-bevy-018
title: "Comparing Godot 4.6 (Wasm SIMD, Jolt & Android 16 KB) vs. Bevy 0.18–0.19 & Raw wgpu for ROC Arcade Hosts"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-06-25"
related_items:
  - godot-44-to-46-2025-2026-jolt-physics-wasm-simd-android-16kb-and-uid-preloading-2026.md
  - godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md
  - libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md
---

# Comparing `Godot 4.6` (Wasm SIMD, `Jolt` & Android `16 KB`) vs. `Bevy 0.18`–`0.19` & Raw `wgpu` for `ROC Arcade` Hosts

- **Status**: `r2` (Deep Comparative Host Evaluation)
- **Lane**: `games-and-engines` (Lane 1)
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [`Godot 4.4`–`4.6` Deep Dive](./godot-44-to-46-2025-2026-jolt-physics-wasm-simd-android-16kb-and-uid-preloading-2026.md)
  - [`Godot 4.5`–`4.6` Production Milestones](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
  - [`LibGodot` Embedding & `AccessKit` Patterns](./libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md)
  - [Android 15+ 16 KB ELF Page-Size Alignment](../topics-concepts/android-ndk-elf-16kb-page-alignment.md)

## 1. Executive Summary

Choosing the rendering and host shell for **`ROC Arcade` (`#28437`)** pits three distinct architectural tiers against each other: **`Godot 4.6`** (batteries-included MIT C++ engine with built-in Jolt, Wasm SIMD, Android 16 KB compliance, and experimental LibGodot), **`Bevy 0.18`–`0.19`** (pure-Rust ECS engine on `wgpu`/WebGPU with Cargo Feature Collections, Automatic Directional Navigation, and June 2026 BSN scenes), and a **raw `wgpu` + `winit` Rust micro-host** ([Godot 4.6 Release](https://godotengine.org/releases/4.6/), [Bevy 0.18 Release — Jan 13, 2026](https://bevy.org/news/bevy-0-18/), [Bevy 0.19 Release — Jun 19, 2026](https://bevy.org/news/bevy-0-19/)).

**Decision Summary**: For `ROC Arcade`'s 298-game catalog—where **pure Roc** already owns deterministic gameplay state, physics, and replay ledgers—**raw `wgpu` + `winit` (or a slim `Bevy 0.18/0.19` feature-collection profile)** beats `Godot 4.6` decisively on browser download size, Roc FFI/Wasm simplicity, and multi-instance embedding. `Godot 4.6` remains superior only if a standalone 3D title explicitly needs a visual scene editor, built-in Jolt 3D physics, and on-device Android authoring (GABE).

## 2. Host Architecture & Feature Matrix (`2026`)

| Dimension                                      | `Godot 4.6` (Jan 2026)                                                                                                                     | `Bevy 0.18` / `0.19` (Jan / Jun 2026)                                                                                                                                 | Raw `wgpu` + `winit` Rust Host                                                                                    |
| :--------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------- |
| **Core Architecture**                          | C++ OOP Scene Tree + GDScript/C# + GDExtension                                                                                             | Pure-Rust ECS (`wgpu` WebGPU/Vulkan/Metal/DX12)                                                                                                                       | Minimal Rust render loop + direct Roc host ABI                                                                    |
| **2026 Headline Milestones**                   | Jolt default 3D physics, Wasm SIMD, Android 16 KB, LibGodot, D3D12 default, AOT Shader Baker                                               | `0.18`: Cargo Feature Collections, Automatic Directional Navigation, `get_components_mut`; `0.19`: BSN scenes, 20× GPU light clustering, `EditableText`, App Settings | Zero engine bloat; full control over swapchain depth (`MaxFramesInFlight <= 2`) and `60 Hz` pacing                |
| **Wasm Download Footprint (Typical 2D Shell)** | Heavy (~5–15 MB+ gzipped C++ engine `.wasm` even with custom export templates)                                                             | Moderate (~2–6 MB gzipped with `0.18` Cargo Feature Collections + `opt-level = "z"` + `wasm-opt`)                                                                     | Smallest (~300 KB–1.2 MB gzipped `wgpu` + 2D sprite renderer)                                                     |
| **Roc Cartridge Bridge**                       | **High Friction**: Must cross C++ GDExtension ABI (`godot-rust`) + Wasmtime or C-ABI Roc glue; no native Wasm-in-Wasm inside browser Godot | **Low Friction**: Native Rust host links Roc C-ABI directly on native or shares linear memory / Wasmtime WIT cleanly                                                  | **Lowest Friction**: Direct Roc platform host in Rust (`roc_alloc` / `step` / `render`) with zero ECS duplication |
| **Android 16 KB Compliance**                   | Out-of-the-box since Godot `4.5`                                                                                                           | Automatic via NDK r28+ / `cargo-ndk` + `RUSTFLAGS`                                                                                                                    | Automatic via NDK r28+ / `cargo-ndk` + `RUSTFLAGS`                                                                |
| **Multi-Instance Embedding**                   | Single instance per process (`LibGodot` singleton limit)                                                                                   | Multi-`App` possible, heavier per-instance ECS world                                                                                                                  | Trivial N concurrent cartridge instances in one process                                                           |

## 3. Answering `r1` Question 1: Browser Download & Time-to-First-Frame

- **Why `Godot 4.6` Is Heavy on Web**: Even with Godot `4.5+` **Wasm SIMD** enabled by default and export-template stripping, shipping Godot's C++ runtime, scene tree, physics servers, and WebGL2 compatibility layer produces multi-megabyte gzipped `.wasm` payloads and noticeable shader/Wasm instantiation pauses before first frame—acceptable for a standalone indie web game, but slow for an instant-click **298-game arcade browser** (`pkgs/id-explorer/super/`).
- **Where `Bevy 0.18`–`0.19` Improved**: `Bevy 0.18` introduced **Cargo Feature Collections** (`2d_bevy_render`, etc.) so 2D shells can strip 3D PBR, Solari, and atmosphere shaders, plus **Automatic Directional Navigation** for controller/keyboard arcade menus ([Bevy 0.18 Release](https://bevy.org/news/bevy-0-18/), [Bevy 0.18→0.19 Migration Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/)). `Bevy 0.19` further cut large-scene frame times (`19.3 ms → 11.8 ms` static, `22.1 ms → 16.2 ms` moving) and added built-in `EditableText` and App Settings ([Bevy 0.19 Release](https://bevy.org/news/bevy-0-19/)).
- **Why Raw `wgpu` Still Wins for Instant Arcade Boot**: For a 2D pixel/vector arcade shell whose game logic lives in compiled Roc `.wasm`, a dedicated `wgpu` + `winit` shell (or WebGL2/Canvas2D fallback in `pkgs/id-explorer/super/`) boots in sub-second time with a fraction of Bevy's or Godot's binary weight.

## 4. Answering `r1` Question 2: Roc FFI / Wasm Bridge Architecture

- **Embedding Roc inside Godot `4.6` (GDExtension)**: Requires compiling a Rust `cdylib` using `godot-rust` (`gdext`), marshaling Godot input/frame ticks into either a statically linked Roc object or an embedded Wasmtime instance, and copying sprite/audio draw lists back into Godot `CanvasItem` / `MultiMeshInstance2D` nodes. In the browser, Godot already runs inside Wasm, so nesting a second Wasmtime engine inside Godot's Wasm export is impractical—forcing a JS-glue bridge between two Wasm instances.
- **Embedding Roc inside Rust (`Bevy 0.18+` or Raw `wgpu`)**: Both the host and Roc's platform glue live in the **same Rust workspace**. On native Linux/macOS/Windows/Android, Roc compiles to an object file linked directly into the Rust binary with zero FFI serialization; on Web, Roc compiles to a lightweight `.wasm` module driven directly by `pkgs/id-explorer/super/` or a thin `wgpu` shell.

## 5. Trade-Offs & Failure Modes

1. **Dual-State-Machine Duplication**: Running a pure-Roc game inside either Godot's Scene Tree or Bevy's ECS creates two competing sources of truth (Roc's immutable `Model` vs. Godot Nodes / Bevy Entities). Keeping the host as a thin stateless renderer of Roc's `DrawList` avoids synchronization bugs.
2. **Jolt Non-Determinism**: Godot `4.6`'s default **Jolt Physics** improves 3D rigid-body stability over legacy Godot Physics, but is **not bit-exact cross-platform deterministic**—violating `ROC Arcade`'s rollback and simultaneous multi-replay overlay requirement (`id-replay-overlay`, R9) if gameplay physics were delegated to Jolt.
3. **Bevy Breaking-Change Cadence**: Bevy releases breaking minor versions roughly every 4–6 months (`0.18` Jan 2026 → `0.19` Jun 2026), adding ongoing migration churn compared to a small, stable `wgpu` 2D shell.

## 6. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - `Godot 4.5`–`4.6` ship Wasm SIMD, built-in Jolt 3D default, Android 16 KB page support, D3D12 Windows default, AOT Shader Baker, and experimental desktop-only `LibGodot` ([Godot 4.5 Release](https://godotengine.org/releases/4.5/), [Godot 4.6 Release](https://godotengine.org/releases/4.6/)).
  - `Bevy 0.18` (Jan 13, 2026) introduced Cargo Feature Collections, Automatic Directional Navigation, Font Variations, and safe `EntityMut::get_components_mut`; `Bevy 0.19` (Jun 19, 2026) introduced BSN scenes, `EditableText`, App Settings, and GPU light clustering ([Bevy 0.18 Release](https://bevy.org/news/bevy-0-18/), [Bevy 0.19 Release](https://bevy.org/news/bevy-0-19/)).
- **Vendor Claims**:
  - Bevy `0.19`'s `20×` light-clustering speedup and `19.3 ms → 11.8 ms` static scene timings come from Bevy's own `many_lights` and large-scene benchmarks; 2D arcade shells will not see equivalent gains.
  - Quoted Wasm download size bands (~5–15 MB Godot vs. ~2–6 MB Bevy vs. ~0.3–1.2 MB raw `wgpu`) are architectural envelopes that should be measured with our exact `ROC Arcade` test cartridge in CI.
- **Speculation / Open Questions**:
  - Whether Bevy's upcoming BSN asset-file loading and WebGPU browser ubiquity on iOS/Android Safari will make a slim Bevy `0.19+` 3D Arcade Room viable as an alternative to `pkgs/id-explorer/super/`'s current web renderer.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`ROC Arcade` (`#28437`) & `Roc`**: Standardize on a **thin Rust `wgpu` + `winit` native host** (plus browser Canvas/WebGPU in `Super`) so pure Roc remains the sole source of deterministic game state, keeping Wasm downloads fast and replay overlays bit-exact.
- **`Super` & `Launchpad`**: If `Super` ever upgrades its 3D Arcade Room to a Rust-native 3D shell, **`Bevy 0.18`/`0.19`** (using 2D/3D Cargo Feature Collections + Automatic Directional Navigation) integrates cleanly into our Rust monorepo without Godot's C++/GDExtension split.
- **`id` & `Fleet`**: Avoiding Godot's C++ toolchain keeps Nix builds, Android 16 KB `cargo-ndk` pipelines, and `Fleet` headless replay verification 100% inside the existing Rust + Roc + Nix stack.

## 8. Primary Citations

- [Godot 4.5 Release Announcement](https://godotengine.org/releases/4.5/)
- [Godot 4.6 Release Announcement](https://godotengine.org/releases/4.6/)
- [Bevy 0.18 Release Notes (Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
- [Bevy 0.19 Release Notes (Jun 19, 2026)](https://bevy.org/news/bevy-0-19/)
- [Bevy 0.18 to 0.19 Migration Guide (`WGPU_SETTINGS_PRIO`, Feature Collections)](https://bevy.org/learn/migration-guides/0-18-to-0-19/)
- [Bevy's Sixth Birthday Recap (Aug 10, 2026)](https://bevy.org/news/bevys-sixth-birthday/)

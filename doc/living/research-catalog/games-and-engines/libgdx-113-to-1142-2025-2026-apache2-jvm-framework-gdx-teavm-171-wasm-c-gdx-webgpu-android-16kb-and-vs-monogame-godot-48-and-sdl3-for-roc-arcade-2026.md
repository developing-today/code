# libGDX 1.13–1.14.2 (2025–2026): Apache-2.0 JVM Framework, `gdx-teavm` 1.7.1 Wasm/C, `gdx-webgpu`, Android 16 KB Alignment & Trade-offs vs. MonoGame, Godot 4.8, and SDL3 for ROC Arcade

- **Status**: Researched (2026-12-27)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Program Alignment**: ROC Arcade Catalog (`Refs #28437`), Research Library (`Refs #20785`), Android 16 KB & Wasm delivery
- **License**: Apache-2.0 (libGDX core, `gdx-teavm`, `gdx-webgpu`, `gdx-liftoff`)
- **Next Refresh**: 2027-06-27

## 1. Executive Summary & Verdict for ROC Arcade

**libGDX** remains the flagship Apache-2.0, code-first JVM/Kotlin game framework powering commercial indie hits across desktop, Android, iOS, and web. Between **January 2025 (`1.13.1`)** and **December 2026 (`1.14.2` + `gdx-teavm 1.7.1` + `gdx-liftoff 1.14.2.5`)**, the ecosystem modernized on four fronts:

1. **Core Hardening (`1.14.0`–`1.14.2`)**: Replaced reflection-heavy `Pools` with explicit `PoolManager` / `DefaultPool`, moved Maven publishing to Sonatype Central Portal (`1.13.5`), upgraded iOS to **MobiVM 2.3.24** and `MetalANGLEKit 1.2.1`, added OpenGL ES 3.0 multisample FBOs, and expanded Tiled class/template object loaders.
2. **Post-GWT Web & Native C (`gdx-teavm 1.7.1`, Dec 2026)**: `xpenatan/gdx-teavm` (using **TeaVM 0.17.1**) now compiles libGDX bytecode to **JavaScript**, **WebAssembly**, and **native C** (`backend-glfw`, `backend-android`, experimental `backend-ios`), cleanly superseding legacy GWT.
3. **Modern GPU Escape Hatch (`gdx-webgpu`, Nov 2026)**: `io.github.monstroussoftware.gdx-webgpu` (built on `xpenatan/jWebGPU` over `wgpu-native`/Dawn) provides an Apache-2.0 WebGPU backend path beyond libGDX's OpenGL (ES) 2.0/3.0 baseline.
4. **Android 16 KB Page-Size Reality Check**: Core `libgdx.so` binaries have been 16 KB ELF-aligned since `1.13.0+` (`gdx-jnigen#73`), yet real-world Play Console rejections persisted through 2026 due to stale `android/libs/` caches, mixed dependency versions, and third-party JNI extensions shipping 4 KB-aligned `libc++_shared.so`.

**Verdict for `developing-today/code` & ROC Arcade**: Do **not** adopt libGDX as the ROC Arcade host runtime—our native Rust/Zig + SDL3/wgpu host avoids JVM startup overhead, OpenGL-first abstractions, and RoboVM/MobiVM iOS constraints. **Do** harvest four high-leverage engineering lessons: (a) reflection-free explicit pool registries (`PoolManager`) for deterministic AOT/Wasm builds, (b) mandatory CI ELF 16 KB LOAD-segment audits across _all_ bundled Android `.so` files, (c) security-pinned project scaffolding (`gdx-liftoff` + `Locale.ROOT`), and (d) tracking `gdx-teavm`'s bytecode-to-Wasm/C pipeline as a cross-target benchmark.

## 2. Architecture & History (2010–2026)

libGDX was created by Mario Zechner (`badlogic`) as a thin, non-opinionated Java wrapper over OpenGL (ES), OpenAL, and native C/C++ libraries (`gdx-jnigen`) rather than an editor-driven engine:

- **Backend Abstraction**: Core game logic lives in a portable `:core` module implementing `ApplicationListener`, while thin platform launchers bind **LWJGL3** (desktop), **Android** (`AndroidGraphics`/`AndroidAudio`), **iOS** (MobiVM/RoboVM + `MetalANGLEKit`), and **Web** (legacy GWT or modern `gdx-teavm`).
- **GC-Conscious Runtime Design**: To avoid Dalvik/ART and browser GC frame spikes, libGDX ships custom zero-boxing collections (`IntArray`, `LongSet`, `ObjectMap`, `PooledEngine`), direct `ByteBuffer` vertex/audio transfers, and mutable math structs (`Vector2`/`Vector3`).
- **Ecosystem Composition**: Rather than bundling a monolithic editor, libGDX relies on modular Apache-2.0/MIT extensions: **gdx-liftoff** (official Gradle project generator since Aug 2024), **KTX** (Kotlin extensions), **Scene2D / VisUI** (UI), **Box2D** (physics), and **Tiled** (TMX/TMJ maps).

## 3. 2025–2026 Release Timeline & Technical Changes

| Release / Component                  | Date                    | Verified Highlights & Breaking Changes                                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------ | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **libGDX 1.13.1**                    | Jan 8, 2025             | Bugfix release; 16 KB page-size aligned core natives (`gdx-jnigen#73`) available in `1.13.0+`.                                                                                                                                                                                                                                                                                                                                |
| **libGDX 1.13.5**                    | May 13, 2025            | Migrated Maven artifact deployment from sunsetting Sonatype OSSRH to Sonatype Central Portal (`central.sonatype.com`).                                                                                                                                                                                                                                                                                                        |
| **libGDX 1.14.0**                    | Oct 19–20, 2025         | Deprecated `Pools` (reverting `1.13.5` changes) in favor of reflection-free `DefaultPool` / `PoolManager`; merged `StringBuilder` into `CharArray`; `JsonValue#get` made case-sensitive (`getIgnoreCase()` added); `JsonMatcher` + `O(1)` `JsonValue#last`; `Lwjgl3ApplicationConfiguration.useGlfwAsync()`; OpenGL ES 3.0 multisample FBOs; FreeType `2.13.3`; `MetalANGLEKit 1.2.1`; Tiled class & template object support. |
| **libGDX 1.14.1 & 1.14.2**           | May 16–28, 2026         | iOS upgraded to **MobiVM 2.3.24**; replaced `IOSAudio#willTerminate` with `Audio#dispose`; added `LongSet`, `putMissing()`, `Input#KeyboardHeightObserver`, `ScrollPane#smoothScroll()`; fixed LWJGL3 OGG memory leak & Android back-button crash (`#7775`); `1.14.2` hotfix reverted accidental breaking return-type changes in `InputMultiplexer`/set `addAll`.                                                             |
| **`gdx-webgpu` (MonstrousSoftware)** | Sep 2025 – Nov 12, 2026 | Apache-2.0 WebGPU backend (`backend-desktop`) built atop `xpenatan/jWebGPU` (`wgpu-native` / Dawn), bringing modern compute/render pipelines to libGDX.                                                                                                                                                                                                                                                                       |
| **`gdx-teavm` 1.7.1**                | Dec 8, 2026             | Targets libGDX `1.14.2` with **TeaVM 0.17.1**; first-class Gradle plugin (`com.github.xpenatan.gdx-teavm`) emitting **JS**, **WebAssembly**, and **native C** (`backend-glfw`, `backend-android`, experimental `backend-ios`) plus FreeType and GameController modules.                                                                                                                                                       |
| **`gdx-liftoff` 1.14.2.5**           | Dec 2026                | Ships **Gradle 9.9.4** security patch, patches Construo JDK downloads against "Java4Shell" Base64 flaws, defaults new projects to **Java 11** and **Kotlin 2.3.21**, configures `gdx-teavm` + VisUI out of the box, and enforces `Locale.ROOT` casing.                                                                                                                                                                        |

## 4. Design Trade-offs, Failure Modes & Governance Notes

### 4.1 Reflection-Free Pooling & AOT/Wasm Portability

In `1.13.5`, libGDX attempted `Pools` refactors that broke Android desugaring and reflection-constrained runtimes. `1.14.0` pivoted cleanly to **`PoolManager`**, requiring callers to register pooled classes explicitly (`#addPool` or constructor). This mirrors a core principle for ROC Arcade and Wasm/NativeAOT targets: **runtime reflection is a portability tax** that breaks tree-shaking, AOT stripping, and deterministic snapshots.

### 4.2 Android 16 KB Page-Size Alignment Failure Modes

Google Play enforced 16 KB memory-page alignment for 64-bit native libraries (`arm64-v8a`, `x86_64`) targeting Android 15+ starting November 1, 2025 (with full submission blocking by May 1, 2026). Although libGDX core `.so` files were rebuilt with 16 KB alignment in `1.13.0+`, issues `#7695`, `#7855`, and `gdx-box2d#1` exposed four recurring real-world failure modes:

- **Stale checked-in `android/libs/` artifacts** silently overriding newly resolved Gradle natives.
- **Transitive NDK `libc++_shared.so` misalignment** when third-party extensions compile with older NDKs (< r28) without `-Wl,-z,max-page-size=16384`.
- **Mixed dependency graphs** (e.g., core `1.13.5` paired with `1.13.1` extensions) producing inconsistent APK Analyzer reports.
- **`minSdk < 23` compressed `.so` packaging**, which prevents uncompressed page-aligned direct loading from the APK.

### 4.3 OpenGL Legacy Ceiling vs. `gdx-webgpu` & `MetalANGLEKit`

Core libGDX still targets OpenGL (ES) 2.0/3.0, relying on `MetalANGLEKit` (ANGLE over Metal) for iOS and LWJGL3 OpenGL on desktop/macOS. While `gdx-webgpu` offers a promising Apache-2.0 bridge via `jWebGPU`, it remains an external community extension rather than an upstream-mandated renderer—creating API split risk compared to engines with first-party Vulkan/Metal/WebGPU backends (Godot 4.8, SDL3 `SDL_GPU`, `wgpu-rs`).

### 4.4 Release Coordination & Bus-Factor Signals

As documented in the `gdx-liftoff` release notes, `1.14.1` shipped as an uncoordinated "surprise release" from upstream without prior maintainer notice, immediately requiring the `1.14.2` hotfix to revert breaking collection/input return types. Furthermore, **RoboVM still pins projects to Java 8 language features** even though `gdx-liftoff` now defaults new projects to Java 11 for TeaVM/GWT parity.

## 5. Cross-Platform Comparison: libGDX vs. MonoGame/FNA, Godot 4.8, Stride & SDL3/wgpu

| Dimension                  | libGDX 1.14.2 + `gdx-teavm 1.7.1`                     | MonoGame 3.8.5 / FNA         | Godot 4.8                        | Stride 4.4 / 4.5-beta      | SDL3 3.4 + `wgpu-rs` (ROC Host)        |
| -------------------------- | ----------------------------------------------------- | ---------------------------- | -------------------------------- | -------------------------- | -------------------------------------- |
| **License**                | Apache-2.0                                            | MS-PL / zlib                 | MIT                              | MIT                        | zlib / MIT-Apache-2.0                  |
| **Primary Languages**      | Java 11 (8 for RoboVM), Kotlin 2.3                    | C# (.NET / NativeAOT)        | GDScript, C#, GDExtension        | C# (.NET 10 / NativeAOT)   | Rust, Zig, C, Roc                      |
| **Graphics API**           | OpenGL (ES) + `MetalANGLEKit`; community `gdx-webgpu` | DX12/Vulkan milestone; FNA3D | Vulkan Mobile / Forward+ / GLES3 | Vulkan, D3D12, SPIR-S/SDSL | Vulkan, Metal, D3D12, WebGPU           |
| **Web / Wasm Story**       | Strong via `gdx-teavm 1.7.1` (JS + Wasm); legacy GWT  | Experimental / community     | Wasm + SIMD (heavier runtime)    | Limited web focus          | Native `wasm32` + WebGPU/WebGL2        |
| **Android 16 KB**          | Core compliant (`1.13.0+`); watch 3P JNI `.so`        | Compliant in current .NET    | Compliant (`4.5+`)               | .NET 10 Android compliant  | Controlled directly via NDK r28+       |
| **Determinism / Rollback** | Manual (GC discipline + fixed-step)                   | Manual (fixed-timestep XNA)  | Manual / GDExtension             | Manual (BepuPhysics)       | First-class linear memory / fixed-step |

## 6. Concrete Relevance to `developing-today/code` & Actionable Recommendations

1. **Android 16 KB CI Gate (`id` / `launchpad` / ROC Arcade Android builds)**: Add an automated `readelf -l` / `zipalign` verification step in CI that inspects _every_ `.so` inside built APKs/AABs (including transitive native libs like `libc++_shared.so`) for `Align 0x4000` (16 KB) rather than assuming upstream crates/SDKs are aligned.
2. **Reflection-Free Resource Pooling in ROC Arcade**: Follow libGDX `1.14.0`'s `PoolManager` lesson—forbid dynamic reflection in cartridge/host contracts so Wasm and NativeAOT/static builds stay deterministic, small, and tree-shakeable.
3. **Scaffold Security Hygiene**: Mirror `gdx-liftoff 1.14.2.5`'s practices—pin toolchain download URLs with SHA-256 verification, enforce `Locale.ROOT` / ASCII-invariant case folding in parsers and asset paths, and publish OS-specific minimal CLI archives.
4. **Cross-Compilation Watchlist**: Track `gdx-teavm 1.7.1`'s TeaVM C/Wasm backend and `gdx-webgpu`'s `wgpu-native` integration as real-world case studies for single-codebase multi-target (WebAssembly + Desktop + Android) game packaging.

## 7. Fact vs. Claim vs. Speculation Audit

- **Verified Facts**: libGDX `1.13.5` (May 13, 2025), `1.14.0` (Oct 19–20, 2025), `1.14.1`/`1.14.2` (May 16–28, 2026) changelogs and release tags; `gdx-teavm 1.7.1` (Dec 8, 2026) targeting libGDX `1.14.2` + TeaVM `0.17.1`; `gdx-webgpu` Maven releases through Nov 12, 2026; `gdx-liftoff 1.14.2.5` (Gradle `9.9.4`, Java 11 default, Kotlin `2.3.21`); Google Play's Nov 1, 2025 / May 1, 2026 16 KB page-size enforcement and libGDX `#7695`/`#7855` reports.
- **Vendor / Maintainer Claims**: `gdx-teavm` experimental iOS C-backend viability and `gdx-webgpu` desktop/web feature parity require project-specific benchmarking before production adoption.
- **Speculation / Forward-Looking**: Whether upstream libGDX will adopt `gdx-webgpu` or `gdx-teavm` as first-party backends in a future `1.15`/`2.0` release remains undecided.

## 8. Related Research Catalog Articles

- [MonoGame 3.8.3–3.8.5 & FNA (2025–2026)](./monogame-383-to-385-and-fna-2025-2026-nativeaot-dx12-vulkan-milestone-and-xna-indie-preservation-2026.md)
- [Godot 4.5–4.7 Android 16 KB, Stencil Buffers & Export Templates](./godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026.md)
- [Godot 4.8 (Dec 2026) Docks, Embedded 2D Edit & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [Stride 4.3–4.4.4 & 4.5-beta (.NET 10, NativeAOT, SPIR-S/SDSL)](./stride-43-to-444-and-45-beta-2025-2026-dotnet10-nativeaot-spir-s-sdsl-shader-compiler-vulkan-d3d12-bepu-and-avalonia-editor-vs-godot-48-and-monogame-for-roc-arcade-2026.md)
- [SDL3 3.4 (`SDL_GPU`, App Callbacks, Android & Wasm Game Hosts)](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [wgpu & Naga (2025–2026) Pure-Rust WebGPU & WGSL Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## 9. Primary Sources

- [libGDX Official Site](https://libgdx.com/)
- [libGDX GitHub Releases (`1.13.1`–`1.14.2`)](https://github.com/libgdx/libgdx/releases)
- [libGDX 1.14.0 Release Notes (Oct 20, 2025)](https://libgdx.com/news/2025/10/gdx-1-14-0)
- [libGDX 1.14.1 & 1.14.2 Release Notes (May 28, 2026)](https://libgdx.com/news/2026/05/gdx-1-14-1)
- [xpenatan/gdx-teavm GitHub Repository](https://github.com/xpenatan/gdx-teavm)
- [com.github.xpenatan.gdx-teavm Maven Artifacts (`1.7.1`, Dec 8, 2026)](https://mvnrepository.com/artifact/com.github.xpenatan.gdx-teavm)
- [xpenatan/jWebGPU GitHub Repository](https://github.com/xpenatan/jWebGPU)
- [MonstrousSoftware `gdx-webgpu` Maven Usages (Nov 12, 2026)](https://mvnrepository.com/artifact/com.badlogicgames.gdx/gdx-platform/1.13.5/used-by)
- [libgdx/gdx-liftoff Releases (`1.14.2.5`, Dec 2026)](https://github.com/libgdx/gdx-liftoff/releases)
- [libGDX Issue #7695: Android 16 KB Page-Size Alignment](https://github.com/libgdx/libgdx/issues/7695)
- [libGDX Issue #7855: 16 KB Page Size Play Console Publishing](https://github.com/libgdx/libgdx/issues/7855)
- [libgdx/gdx-box2d Issue #1: 16 KB Page Support & `libc++_shared.so`](https://github.com/libgdx/gdx-box2d/issues/1)

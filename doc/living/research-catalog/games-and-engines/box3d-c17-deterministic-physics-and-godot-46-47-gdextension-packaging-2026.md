# Box3D (C17 Deterministic 3D Physics) & Godot 4.6–4.7 Multi-Platform GDExtension Packaging (2026)

- **Slug**: `box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026`
- **Category**: Deterministic Physics Engines, C17/FFI Extensions & Godot 4.6–4.7 Packaging
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Box3D C17 Deterministic Physics & Replay for ROC Arcade Starter](./box3d-c17-deterministic-physics-and-replay-for-roc-arcade-starter.md)
  - [Godot 4.5 to 4.6: Jolt Physics, LibGodot, AccessKit & Android (2026)](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
  - [Godot 4.8 (Dec 2026): Docks, Embedded 2D Editing, Texture Streaming & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

While **Godot `4.6`–`4.7`** cemented **Jolt** as its default 3D physics backend alongside **AccessKit** accessibility, **LibGodot** embedding, and a sub-150 MB MIT editor ([Best Unity Alternatives 2026](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives), [Godot Web Export Docs](https://docs.godotengine.org/en/latest/tutorials/export/exporting_for_web.html)), **`box3d-godot`** illustrates a rising 2026 pattern for **cross-platform deterministic 3D physics** packaged cleanly via GDExtension ([Stink-O/box3d-godot](https://github.com/Stink-O/box3d-godot/blob/main/README.md)). Written in portable **C17** with data-oriented layout, SIMD, multithreading, **cross-platform determinism**, and built-in **recording & replay**, `box3d-godot` ships a single prebuilt multi-platform addon zip (Windows, Linux, macOS, Android, and Web) targeting Godot `>= 4.6` (`4.7` demo)—offering a crisp reference for packaging deterministic native/Wasm physics kernels across desktop, mobile, and web.

## 2. Architecture & Multi-Platform Packaging Breakdown

| Dimension                       | Box3D (`box3d-godot`)                                                                                                                                                                                                                     | Godot `4.6`–`4.7` Baseline                                                                                                                                                                                                     |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Core Design**                 | Portable **C17**, data-oriented, multithreaded + SIMD, optimized for large piles of bodies, **cross-platform deterministic**, built-in **recording & replay** ([box3d-godot](https://github.com/Stink-O/box3d-godot/blob/main/README.md)) | Default **Jolt 3D Physics** (`4.6`), SSR rewrite, **AccessKit** screen-reader support, **LibGodot** library embedding ([Unity Alternatives 2026](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives)) |
| **Collision & Queries**         | CCD, contact events, convex hulls/capsules/spheres/triangle meshes/height fields, multi-shape bodies, ray/shape/overlap queries, sensors, character mover                                                                                 | Full built-in 2D + 3D physics servers + GDExtension plug-in ABI                                                                                                                                                                |
| **Multi-Platform Distribution** | Single `addons/box3d/` zip bundling prebuilt `.so`/`.dll`/Wasm libraries for **Windows, Linux, macOS, Android, and Web** (both `template_debug` and `template_release`)                                                                   | Single <150 MB MIT editor; zero royalties/fees; free console middleware via Godot Foundation                                                                                                                                   |
| **Version & ABI Gate**          | Loads strictly on **Godot `>= 4.6`** (`4.5` and earlier refuse it); `box3d.gdextension` manifest requires exact character-for-character binary filenames                                                                                  | Exported games require `template_release` binaries (editor uses `template_debug`)                                                                                                                                              |

## 3. Trade-Offs & Failure Modes

- **Editor-Works / Export-Crashes Binary Split**: As `box3d-godot` explicitly documents, Godot editors load `template_debug` shared libraries while exported builds load `template_release`—omitting `template_release` in CI packaging produces silent "works in editor, crashes immediately on export" failures ([box3d-godot](https://github.com/Stink-O/box3d-godot/blob/main/README.md)).
- **Portable C17 Determinism vs. Rust/Zig Native Kernels**: Writing a deterministic physics core in portable C17 simplifies shipping across Windows/Linux/macOS/Android/Web with one `scons` or `zig cc` pipeline, though teams using Rust (`rapier` `enhanced-determinism`) or Roc/Zig must still enforce identical floating-point rounding/FMA flags across x86_64, ARM64, and Wasm32.

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437`)

- **Deterministic Replay-First Physics Contract**: `box3d-godot`'s pairing of **cross-platform determinism + built-in recording & replay** in a tiny portable C17 core validates exposing a minimal C-ABI/Wasm deterministic simulation & replay boundary for 2D/3D ROC Arcade titles (enabling both golden-frame CI and GGRS rollback).
- **Debug vs. Release Packaging CI Check**: Mirror `box3d.gdextension`'s manifest discipline by validating both debug and release target artifacts for all 5 platforms (Linux, macOS, Windows, Android, Web) in a single automated check before publishing.

## 5. Verification & Epistemic Notes

- **Verified Facts**: `box3d-godot` portable C17 implementation, data-oriented design, multithreading + SIMD, cross-platform determinism, recording & replay, collision primitives/CCD/sensors/character mover, single multi-platform zip (Windows/Linux/macOS/Android/Web), `>= 4.6` version gate (`4.7` demo), and `template_debug` vs. `template_release` export crash pitfall are verified from `github.com/Stink-O/box3d-godot`. Godot `4.6` MIT `$0` license, sub-150 MB editor, default Jolt 3D Physics, SSR rewrite, AccessKit, and LibGodot are verified from `blog.udonis.co` and `docs.godotengine.org`.

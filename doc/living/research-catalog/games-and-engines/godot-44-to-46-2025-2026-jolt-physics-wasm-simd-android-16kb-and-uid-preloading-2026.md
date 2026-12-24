---
slug: godot-44-to-46-2025-2026-jolt-physics-wasm-simd-android-16kb-and-uid-preloading-2026
title: "Godot 4.4–4.6 (2025 – Mar 2026): Built-In Jolt Physics, WebAssembly SIMD, Out-of-the-Box Android 16 KB Pages, visionOS & Resource UID Preloading"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - godot-46-wasm-simd-and-jolt-comparison-against-bevy-018.md
  - picotron-beta-v030-mar-2026-lexaloffle-fantasy-workstation-480x270-userland-os-and-p64-png-carts-2026.md
---

# `Godot 4.4`–`4.6` (2025 – Mar 2026): Built-In `Jolt Physics`, WebAssembly SIMD, Out-of-the-Box Android `16 KB` Pages, `visionOS` & Resource `UID` Preloading

## Summary

Across **`Godot 4.4`** (2025), **`Godot 4.5`** (`4.5.2` Mar 19, 2026), and **`Godot 4.6`** (early 2026), the MIT-licensed open-source engine matured from a post-`4.0` rebuild into a production-ready 2D/indie-3D powerhouse: merging **`Jolt Physics`** into core (`4.4`), shipping **WebAssembly SIMD** and **out-of-the-box Android `16 KB` page-size compliance** (`4.5`, `.NET 9+` required for C#), adding native **`visionOS`** windowed export, expanding **`.uid` resource preloading** so moved assets never break script paths, and refining lightmapping/SSR (`4.6`).

## Architecture & Evolution

- **Physics & Assets (`4.4`–`4.6`)**:
  - **`Jolt Physics` Built-In (`4.4+`)**: Integrated directly into Godot core without installing a separate plugin—note that projects needing substitute joints (`JoltHingeJoint3D`, etc.) still opt into the external `godot-jolt` GDExtension (`4.3`–`4.6` compatible).
  - **UID Resource Preloading (`4.4`–`4.5`)**: Scripts can preload scenes/resources by stable `UID` (`Ctrl`/`Cmd` drag-and-drop) instead of fragile file paths, preventing refactor breakage.
- **Platform Targets (`4.5`–`4.6`)**:
  - **WebAssembly SIMD (`4.5+`)**: Enabled automatically for smoother CPU-bound browser games.
  - **Android `16 KB` Pages (`4.5+`)**: Native Play Store Nov 2025 compliance out of the box (plus edge-to-edge system bar rendering and raw Android camera feed access).
  - **Wayland (`4.4+`) & `visionOS` (`4.5+`)**: First-class Linux Wayland and windowed spatial computing exports.
- **Verifiable Adoption (2025–2026)**:
  - **Global Game Jam 2025** (`4,108` respondents): Unity `64%`, **Godot `20%`**, Unreal `11%`, GameMaker `3%`.
  - **GMTK Game Jam 2025** (`9,724` entries): Godot reached **`~39%`** share among solo/small-team jam creators, alongside commercial releases (_Buckshot Roulette_, _Halls of Torment_, _Brotato_, _Dome Keeper_, _Cassette Beasts_).

## Design Trade-Offs & Failure Modes

- **Single-Precision Default vs. Double-Precision**: Official builds ship single-precision; double-precision `godot-jolt` binaries (`*_double`) cannot mix with official single-precision engine builds.
- **Not a Pure-Functional Cartridge Runtime**: Unlike `WASM-4` or pure-Roc hosts, Godot's mutable scene tree and GDScript/C# runtime require extra discipline for deterministic rollback netcode.

## Cross-Platform, Wasm & Android Implications

- One MIT codebase exports to Linux/macOS/Windows, WebAssembly SIMD, Android (`16 KB` compliant), iOS, and `visionOS`—making Godot a strong benchmark against `Bevy 0.18` for 2D/3D arcade hosts.

## Concrete Relevance to `developing-today/code`

- **Engine Host Evaluation**: Compare **[`Godot 4.6` (Wasm SIMD + `Jolt` + Android `16 KB`) against `Bevy 0.18` for `ROC Arcade` (`#28437`)](godot-46-wasm-simd-and-jolt-comparison-against-bevy-018.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Godot 4.4` core `Jolt Physics` merge & substitute-joint caveat (`godot-jolt/godot-jolt` releases), `Godot 4.5`/`4.5.2` (Mar 19, 2026; WebAssembly SIMD, Android `16 KB` page support + `.NET 9+` requirement, `visionOS` windowed export, raw Android camera feed, UID preloading), `Godot 4.6` release, and GGJ 2025 (`20%`) / GMTK 2025 (`~39%`) survey figures are verified from `godotengine.org`, `github.com/godot-jolt/godot-jolt`, and `strayspark.studio` (Apr 1, 2026).

## Primary Citations

- [Godot Engine — `Godot 4.5` Release Page (`4.5.2`, Wasm SIMD, Android `16 KB`, `visionOS`, UID Preloading)](https://godotengine.org/releases/4.5/)
- [Godot Engine — `Godot 4.6` Release Page](https://godotengine.org/releases/4.6/)
- [GitHub — `godot-jolt/godot-jolt` Releases (Core Merge & Substitute Joints Caveat)](https://github.com/godot-jolt/godot-jolt/releases)
- [StraySpark — Godot's 2025–2026 Growth & Verifiable Jam Numbers (Apr 1, 2026)](https://www.strayspark.studio/blog/godot-explosive-growth-2026)

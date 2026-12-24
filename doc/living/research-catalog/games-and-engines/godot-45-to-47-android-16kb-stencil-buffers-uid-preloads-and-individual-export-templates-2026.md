---
slug: godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026
title: "Godot 4.5–4.7 (2025–2026): Android 16 KB Pages & XR Editor, Stencil Buffers, UID Preloads, visionOS & Sliced Export Templates"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - godot-46-47-android-16kb-and-xr-vs-custom-rust-host.md
---

# `Godot 4.5`–`4.7` (2025–2026): Android `16 KB` Pages & XR Editor, Stencil Buffers, UID Preloads, `visionOS` & Sliced Export Templates

## Summary

From **`Godot 4.5`** through **`Godot 4.6`** and **`Godot 4.7 dev 5`** (Apr 17, 2026), Godot focused heavily on mobile/XR platform compliance, rendering polish, and developer ergonomics: out-of-the-box **Android `16 KB` page-size support** (`.NET 9+` required for C#), **Android XR editor** support (`4.5.2`), **stencil buffers**, **UID-based resource preloading** (resilient to file moves), **native `visionOS` windowed export**, **Wayland `fifo_v1`** pacing, and **`4.7`'s sliced individual export template downloads** plus **`AreaLight3D`** and inline text shader previews.

## Architecture & Evolution

- **Android, Mobile & XR (`4.5`–`4.5.2`, Mar 2026)**:
  - **Android `16 KB` Page Alignment**: Built-in support for Google Play's Nov 1, 2025 `16 KB` requirement (C# projects require `.NET 9+`), minimum SDK bumped to API `24`, edge-to-edge display mode, and raw Android camera feed access.
  - **`4.5.2` Stability & XR (Mar 19, 2026)**: Adds Android XR devices to the Godot XR Editor (`GH-112776`), fixes render-thread shutdown ANRs (`GH-114207`), saves the RenderingDevice pipeline cache on pause (`GH-114463`), and improves UID determinism (`GH-111858`). `4.4` is now EOL while `4.6.x` is the active stable line.
- **Rendering, Shaders & Editor (`4.5`–`4.7 dev 5`)**:
  - **Stencil Buffers & Forward+ PBR (`4.5`)**: Exposes stencil buffers for X-ray/portal effects and replaces the Forward+ BRDF approximation with a DFG LUT + multiscattering energy compensation.
  - **`4.7 dev 5` (Apr 17, 2026)**: Hijacks bulk export-template archives (`GH-117072`) so developers can download _only_ the target-platform templates they need, ports AssetLib to a new versioned API (`GH-112992`), adds inline C++ text-shader previews (`GH-117726`), and introduces rectangular `AreaLight3D` (`GH-108219`).

## Design Trade-Offs & Failure Modes

- **Engine Weight vs. `#28437` ROC Arcade**: Godot excels for full editor-driven 2D/3D/XR games, but carries far more runtime and export-template weight than a pure-Roc/Rust/Wasm arcade cartridge runner.

## Cross-Platform, Wasm & Android Implications

- First-class Android (`arm64`/`arm32`/`x86_64`), Android XR, Meta Quest 3, `visionOS` windowed apps, Wayland Linux, macOS embedded editor windows, and Web exports.

## Concrete Relevance to `developing-today/code`

- **Android & XR Host Comparison**: Evaluate **[`Godot 4.6`/`4.7` Android `16 KB` & XR stack vs. a custom Rust/SDL3 host](godot-46-47-android-16kb-and-xr-vs-custom-rust-host.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Godot 4.5` (Android `16 KB` pages + `.NET 9`, edge-to-edge, camera feed, stencil buffers, UID preloads, `visionOS`, Wayland `fifo_v1`, DFG LUT), `4.5.2` (Mar 19, 2026: Android XR, ANR/RD-cache fixes, `4.4` EOL, `4.6.1` active), and `4.7 dev 5` (Apr 17, 2026: sliced export templates `GH-117072`, AssetLib API, inline shader previews, `AreaLight3D`) are verified from `godotengine.org`.

## Primary Citations

- [Godot Engine — `Godot 4.5` Official Release Page (Android `16 KB`, Stencil Buffers, `visionOS`)](https://godotengine.org/releases/4.5/)
- [Godot Engine — Maintenance Release `Godot 4.5.2` (Mar 19, 2026, Android XR & `4.6.1` Status)](https://godotengine.org/article/maintenance-release-godot-4-5-2/)
- [Godot Engine — Dev Snapshot `Godot 4.7 dev 5` (Apr 17, 2026, Individual Export Templates & `AreaLight3D`)](https://godotengine.org/article/dev-snapshot-godot-4-7-dev-5/)
- [Godot Engine — Dev Snapshot `Godot 4.5 dev 4` (May 13, 2025, Wayland `fifo_v1` & DFG LUT)](https://godotengine.org/article/dev-snapshot-godot-4-5-dev-4/)

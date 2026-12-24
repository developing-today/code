---
slug: godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026
title: "Godot 4.5–4.7 (2025–2026): Vulkan Mobile Crash Fixes, Jolt Physics, Wayland fifo_v1, Android XR & DPITexture Scope Discipline"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - godot-46-47-vulkan-mobile-and-android-xr-reference-shell.md
  - bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026.md
---

# `Godot 4.5`–`4.7` (2025–2026): `Vulkan Mobile` Crash Fixes, `Jolt Physics`, `Wayland` `fifo_v1`, `Android XR` & `DPITexture` Scope Discipline

## Summary

Across **`Godot 4.5`** (`4.5.2` Mar 19, 2026), **`4.6`** (`4.6.1` Feb 2026), and **`4.7 beta 5`** (Jun 3, 2026), Godot matured its mobile, desktop, and physics foundations: shipping critical **Google Play `Vulkan Mobile` & Compatibility crash fixes**, **`Jolt Physics`** transform reliability fixes, **Wayland `fifo_v1`** frame-pacing support, **Android XR** editor support, and deterministic UID generation—while demonstrating strong API scope discipline by renaming `SVGTexture` to experimental `DPITexture`.

## Architecture & Evolution

- **Rendering & Platform Porting**:
  - **Vulkan Mobile & Compatibility (`4.5.2`, Mar 19, 2026)**: Explicitly recommended for all Google Play titles using Vulkan Mobile due to major driver/crash backports (218 fixes from 107 contributors).
  - **Wayland `fifo_v1` (`GH-101454`)**: Clean frame-pacing and suspension logic on modern Linux Wayland compositors.
  - **Forward+ BRDF (`GH-103934`)**: Replaced BRDF approximation with a DFG LUT and multiscattering energy compensation.
  - **Android & XR**: Minimum Android SDK bumped to `24` (`GH-106148`), Android XR device support added to Godot XR Editor (`GH-112776`), and macOS embedded game windows landed (`GH-105884`).
- **Physics, Core & API Hygiene**:
  - **`Jolt Physics` (`GH-115364`)**: Fixed transform updates occasionally being discarded.
  - **Deterministic UIDs (`GH-111858`)**: Improved UID determinism for cleaner version-control diffs.
  - **`SVGTexture -> DPITexture` (`GH-109811`/`GH-109805`)**: Renamed and marked experimental after users mistook editor-icon font oversampling for general-purpose realtime SVG rasterization—a clear lesson in naming narrow utilities honestly.
- **Release Lifecycle Policy**: Active support for a minor branch ends once its successor ships its first patch (`4.4` went EOL and `4.5` moved to partial support after `4.6.1`).

## Design Trade-Offs & Failure Modes

- **Mobile Vulkan Driver Fragmentation**: Shipping games on Android Vulkan requires tracking maintenance releases closely (`4.5.2+` / `4.6.x+`) to avoid driver-specific Play Store crash spikes.
- **Short Active-Support Windows**: Godot's `N` + brief `N-1` policy requires planning minor upgrades roughly every 6–9 months.

## Cross-Platform, Wasm & Android Implications

- Supports GDScript, GDExtension, and `.NET` (with web `.NET` work highlighted at GodotCon 2025), plus Web editor, Android editor, and Android XR targets.

## Concrete Relevance to `developing-today/code`

- **Reference Host Shell**: Evaluate **[`Godot 4.6`/`4.7` Vulkan Mobile & Wayland `fifo_v1` as an arcade host reference](godot-46-47-vulkan-mobile-and-android-xr-reference-shell.md)** alongside Bevy `0.18`.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Godot 4.5 dev 4` (May 13, 2025: `GH-105884` macOS embedded windows, `GH-101454` Wayland `fifo_v1`, `GH-106148` Android min SDK 24, `GH-103934` DFG LUT BRDF), `4.5 beta 6` (Aug 21, 2025: `SVGTexture -> DPITexture` `GH-109811`/`GH-109805`), `4.5.2` (Mar 19, 2026: 218 fixes, Vulkan Mobile Play Store crash recommendation, `GH-115364` Jolt fix, `GH-112776` Android XR, `GH-111858` UID determinism, `4.4` EOL), and `4.7 beta 5` (Jun 3, 2026) are verified from `godotengine.org/article/`.

## Primary Citations

- [Godot Engine — Maintenance Release `Godot 4.5.2` (Mar 19, 2026)](https://godotengine.org/article/maintenance-release-godot-4-5-2/)
- [Godot Engine — Dev Snapshot `Godot 4.5 dev 4` (May 13, 2025)](https://godotengine.org/article/dev-snapshot-godot-4-5-dev-4/)
- [Godot Engine — Dev Snapshot `Godot 4.5 beta 6` (`DPITexture`, Aug 21, 2025)](https://godotengine.org/article/dev-snapshot-godot-4-5-beta-6/)
- [Godot Engine — Dev Snapshot `Godot 4.7 beta 5` (Jun 3, 2026)](https://godotengine.org/article/dev-snapshot-godot-4-7-beta-5/)

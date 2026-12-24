---
slug: godot-46-47-android-16kb-and-xr-vs-custom-rust-host
title: "Evaluating Godot 4.6/4.7 (Android 16 KB + XR Editor) vs. Custom Rust/SDL3 Host for Mobile/XR Apps"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026.md
---

# Evaluating `Godot 4.6`/`4.7` (Android `16 KB` + XR Editor) vs. Custom Rust/SDL3 Host for Mobile/XR Apps

## Starter Summary

Compares [`Godot 4.5`–`4.7` (out-of-the-box Android `16 KB` pages, Android XR, sliced export templates)](godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026.md) against a custom Rust/`SDL3` host for Android/XR apps in `developing-today/code`.

## Key Questions for `r2` Promotion

1. **APK & Startup Footprint**: Measure `Godot 4.6` Android APK size and cold start vs. thin Rust/`SDL3`.
2. **GDExtension Rust Ergonomics**: Check `godot-rust` (`gdext`) ABI compatibility with `Godot 4.6`.

## Primary Citations

- [Godot Engine — `Godot 4.5` Release Page](https://godotengine.org/releases/4.5/)

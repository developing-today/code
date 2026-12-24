---
slug: libgodot-embedded-engine-library
title: "LibGodot (Godot 4.6+): Embedding Godot as a Standalone Library in Native & Mobile Hosts"
category: software-tools
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - godot-46-to-48-libgodot-jolt-web-export.md
  - raylib-60-c99-arcade-host-wasm-roc.md
---

# LibGodot (Godot 4.6+): Embedding Godot as a Standalone Library in Native & Mobile Hosts

## Starter Summary

Shipped in **Godot 4.6** (January 2026) and maintained through **4.8**, **LibGodot** lets developers compile Godot as a shared/static library (`libgodot`) embedded inside an external host application rather than owning the process `main()` loop. This opens a path to mounting Godot 2D/3D arcade viewports inside Rust, Swift/Kotlin mobile apps, or custom `id`/`launchpad` shells.

## Key Questions for `r2` Promotion

1. **ABI & Lifecycle Control**: How cleanly does `libgodot` handle multi-instance creation/teardown, deterministic frame stepping (`iteration()`), and shared Vulkan/Metal/GLES surface handoff with a Rust or Android host?
2. **Binary Footprint**: What is the stripped size of a 2D-only `libgodot` build on Linux `x86_64` and Android `arm64-v8a` compared to [raylib 6.0](raylib-60-c99-arcade-host-wasm-roc.md)?
3. **Wasm Feasibility**: Can `libgodot` be embedded inside a larger Wasm host or is it strictly native desktop/mobile?

## Primary Citations

- [Godot Engine 4.6 Release Summary](<https://en.wikipedia.org/wiki/Godot_(game_engine)>)

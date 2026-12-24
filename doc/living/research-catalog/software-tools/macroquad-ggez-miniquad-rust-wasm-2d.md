# Macroquad & Miniquad: Zero-Boilerplate Rust 2D Engines for Wasm32 & Android

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Scope & Why It Matters

**Macroquad** (Apache-2.0, built atop **miniquad**) is a raylib-inspired, minimal-dependency Rust 2D game framework supporting Windows, Linux, macOS, HTML5/Wasm32, Android, and iOS from a single codebase with automatic 2D geometry batching and a built-in immediate-mode UI ([not-fl3/macroquad](https://github.com/not-fl3/macroquad)). Crucially, Macroquad uses a dependency-free `async`/`await` loop strictly to preserve `main()`'s stack across Wasm and Android event loops without pulling in Tokio or `futures-rs`, making it a prime lightweight baseline against [Godot 4](../software-tools/godot4-web-wasm-android-export-pipeline.md).

## Research Questions for `r2` Promotion

1. **Wasm32 Payload & Cold-Start Benchmark**: Measure stripped `wasm-opt` + Brotli payload size for a Macroquad 2D arcade game vs. Godot 4's ~5 MB baseline.
2. **Android 16 KB ELF & Touch Input**: Verify `cargo-quad-apk` / NDK r28 16 KB alignment compliance and touch/gamepad latency on Android 15+.
3. **Roc FFI Host Suitability**: Evaluate using `miniquad` as a tiny cross-platform graphics/audio/input host for [Roc](../software-tools/roc.md) arcade cartridges.

## Related Catalog Entries

- [Godot 4 Web/Wasm32 & Android Export Pipelines](../software-tools/godot4-web-wasm-android-export-pipeline.md)
- [PICO-8 Fantasy Console Architecture](../software-tools/pico8-fantasy-console-architecture-clones.md)
- [Roc Language](../software-tools/roc.md)

## Initial Sources

- [not-fl3/macroquad (GitHub)](https://github.com/not-fl3/macroquad)
- [Macroquad Official Site](https://macroquad.rs/)

# Starter Draft: `Fyrox 1.0` vs. `Bevy 0.20` & `Godot 4.7` for `ROC Arcade` Tooling

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)
  - [bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md](./bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md)

## Goal

Evaluate whether `Fyrox 1.0`'s built-in `FyroxEd` visual editor and CLI exporter offer a practical pure-Rust option for 3D or editor-heavy prototypes compared to `Bevy 0.20` and `Godot 4.7`.

## Open Questions for `r2`

1. How fast and reliable is `Fyrox 1.0` dynamic plugin hot-reloading vs. `Bevy` + `Subsecond` on Linux/Nix?
2. What are the release `.wasm` and Android 16 KB `.so` binary sizes of a minimal `Fyrox 1.0` CLI export?
3. How significant is Fyrox's single-maintainer bus factor if used only for an internal level-authoring tool?

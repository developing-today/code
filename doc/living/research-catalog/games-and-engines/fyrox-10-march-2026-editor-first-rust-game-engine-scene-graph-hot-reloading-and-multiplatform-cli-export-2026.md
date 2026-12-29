# Fyrox `1.0.0` (March 2026): Editor-First Rust Game Engine, Node Scene Graph, Dynamic Plugin Hot-Reloading, and Multi-Platform CLI Export

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md](./fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md)
  - [bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
  - [godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)

## 1. Architecture & The March 2026 `1.0.0` Milestone

**Fyrox** (started in 2019, previously `rg3d`) reached **`1.0.0` in March 2026** after seven years of iterative `0.x` development (`0.34`, `0.36`, etc.) and roughly `150` contributors ([Fyrox 1.0 Coverage, Apr 2026](https://daily.dev/posts/fyrox-hits-1-0-after-seven-years-rust-lands-in-android-quick-share-887dgovwj); [Fyrox vs ggez 2026](https://faun.dev/toolbox/fyrox-vs-ggez/)).

While **Bevy** represents Rust's code-first ECS paradigm, Fyrox intentionally targets the **editor-first, Godot/Unity-style** workflow in pure Rust:

- **Built-In Visual Scene Editor (`FyroxEd`)**: Ships out of the box with a Unity/Godot-style visual editor, scene hierarchy inspector, asset browser, and prefab workflow—no external third-party editor required ([Fyrox 1.0 Coverage](https://daily.dev/posts/fyrox-hits-1-0-after-seven-years-rust-lands-in-android-quick-share-887dgovwj)).
- **Node-Based Scene Graph (Not Pure ECS)**: Uses a Godot-like typed scene graph with scripts attached to scene nodes, backed by generational arena handles (`Handle<Node>`) rather than archetype ECS tables.
- **Built-In Subsystems**: Includes a PBR 3D/2D renderer, full animation system with a **blending state machine** (enhanced for `1.0`), built-in UI framework (`fyrox-ui`), audio, and serialization.
- **Dynamic Plugin Hot-Reloading & CLI Export**: Compiles game logic as dynamically reloadable Rust plugins (`.so`/`.dll`/`.dylib`) for fast editor iteration without restarting the scene, and `1.0` adds a dedicated **CLI export tool** automating builds for Desktop, WebAssembly, and Mobile (Android/iOS) ([Fyrox 1.0 Coverage](https://daily.dev/posts/fyrox-hits-1-0-after-seven-years-rust-lands-in-android-quick-share-887dgovwj)).

## 2. Design Trade-Offs & Failure Modes

| Dimension                  | Fyrox (`1.0.0`)                                 | Bevy (`0.18`–`0.20`)                           | Godot (`4.5`–`4.7`)                          |
| :------------------------- | :---------------------------------------------- | :--------------------------------------------- | :------------------------------------------- |
| **Core Paradigm**          | Editor-first node scene graph (Rust)            | Code-first archetype ECS (Rust)                | Editor-first node scene graph (C++/GDScript) |
| **Visual Editor**          | Built-in (`FyroxEd`)                            | Experimental / third-party                     | Mature, industry-proven                      |
| **Hot Reloading**          | Dynamic plugin `.so`/`.dll` reload              | `Subsecond` binary hot-patch / dynamic linking | Native GDScript live reload                  |
| **Ecosystem & Bus Factor** | ~150 contributors, heavily led by 1 core author | Large funded/community ecosystem               | Massive global ecosystem & asset store       |

- **Failure Modes & Risks**:
  1. **Bus Factor & Ecosystem Depth**: Even at `1.0.0`, independent 2026 reviews note that a single lead developer writes the overwhelming majority of Fyrox's core code ([Fyrox vs ggez 2026](https://faun.dev/toolbox/fyrox-vs-ggez/)). Third-party plugin/asset ecosystems are much smaller than Bevy's or Godot's.
  2. **Dynamic Plugin ABI Fragility**: Reloading Rust game code via `.so`/`.dll` plugins requires strict compiler/toolchain version lockstep between the editor host and game plugin crate, plus careful state serialization across reloads.
  3. **Determinism & Rollback Fit**: Like Godot, Fyrox's object-oriented scene-graph + built-in engine loop is less naturally suited to strict deterministic fixed-timestep rollback (`GGRS`) than a minimal custom Rust/SDL3/Wasm host or tightly controlled ECS.

## 3. Cross-Platform, Wasm & Android Implications

- **Multi-Platform CLI Export**: `1.0` streamlines packaging for Web (Wasm) and Mobile (Android/iOS) via its new CLI exporter, eliminating manual Gradle/Wasm-bindgen glue for standard projects.
- **Android 16 KB & Binary Size**: Because Fyrox bundles PBR rendering, animation, UI, and audio in Rust, release `.so` and `.wasm` sizes are heavier than minimal 2D engines (`Defold`, `Macroquad`, `WASM-4`) and still require verifying Android 16 KB ELF page alignment in CI.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: Fyrox `1.0.0` shipped in March 2026 after seven years (~150 contributors), featuring a built-in scene editor, Godot-style node scene graph, PBR renderer, animation blending state machine, hot-reloading, and a new multi-platform CLI export tool (Web/Mobile/Desktop).
- **Editorial / Community Assessments**: Positioning Fyrox as the "editor-first, beginner-friendly alternative to Bevy" and highlighting single-maintainer concentration come from April/2026 Rust ecosystem reviews ([Fyrox 1.0 Coverage](https://daily.dev/posts/fyrox-hits-1-0-after-seven-years-rust-lands-in-android-quick-share-887dgovwj); [Fyrox vs ggez 2026](https://faun.dev/toolbox/fyrox-vs-ggez/)).
- **Speculation / Open Questions**: Whether Fyrox `1.0`'s stability promise will attract sustained multi-maintainer funding and broader crate adoption in 2026–2027.

## 5. Relevance to `ROC Arcade` (`#28437`) & `Launchpad`

- **Not the Arcade Host, Useful Reference for Editor Tooling**: For `ROC Arcade`'s deterministic 2D cartridge runtime, a lean `SDL3`/`wgpu` + `rapier2d` + `GGRS` host remains a better fit than a full 3D PBR scene-graph engine. However, Fyrox `1.0`'s **`FyroxEd` dynamic plugin reload architecture** and **multi-platform CLI exporter** are strong references if we build a visual level/cartridge editor in Rust.
- **Next Step**: Compare `Fyrox 1.0` against `Bevy 0.20` and `Godot 4.7` specifically for 3D/editor-heavy prototypes in [fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md](./fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md).

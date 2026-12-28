# Apple `plugins-for-godot` (`GodotRealityKit` & `GodotPHASE` 1.1.0): visionOS Volumetric Rendering, Shader Remapping, and Apple Spatial Audio for ROC Arcade (2026)

- **Catalog lane**: `games-and-engines` (`research-library-lane1`, batch `b144`)
- **Last verified**: `2026-12-28`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary repository**: [`apple/plugins-for-godot`](https://github.com/apple/plugins-for-godot) (MIT license; Objective-C++ `51.1%`; release tag/commit `GodotRealityKit and GodotPHASE 1.1.0`)
- **Primary docs**: [`godotrealitykit/README.md`](https://github.com/apple/plugins-for-godot/blob/main/godotrealitykit/README.md), [`godotrealitykit/documentation/Rendering.md`](https://github.com/apple/plugins-for-godot/blob/main/godotrealitykit/documentation/Rendering.md), [`godotphase/README.md`](https://github.com/apple/plugins-for-godot/blob/main/godotphase/README.md), [Issue #10](https://github.com/apple/plugins-for-godot/issues/10)
- **Companion ecosystem context**: [Godot for Apple Vision Pro](https://godotengine.org/article/godot-apple-vision-pro/) (Dec 1, 2026, Bastiaan Olij), [Ready for XREAL AURA](https://godotengine.org/article/godot-xreal-aura-launch/) (Oct 28, 2026)

## Executive Summary

Apple's official MIT-licensed [`apple/plugins-for-godot`](https://github.com/apple/plugins-for-godot) repository ships two Objective-C++ GDExtension plugins—**`GodotRealityKit`** and **`GodotPHASE`** (at release **`1.1.0`**)—that bridge Godot `4.5+` scenes into Apple's native spatial rendering and spatial audio stacks. Rather than treating visionOS strictly as a full-screen XR headset target, `GodotRealityKit` swaps Godot's renderer for **RealityKit** (`RealitySceneTree`) so Godot games can run inside visionOS shared-space **volumetric windows** alongside other apps while keeping scripting, animation, and simulation inside Godot. Meanwhile, `GodotPHASE` exposes Apple's **PHASE** (Physical Audio Spatialization Engine) across **macOS, iOS, tvOS, and visionOS** with drop-in 3D audio players, mesh-based acoustic occlusion, and automatic shared-space audio alignment with `GodotRealityKit`.

For the **ROC Arcade Catalog** (`#28437`) and `doc/roc-arcade-program/`, this repository is an architectural reference point rather than a core runtime dependency: it demonstrates how a thin host plugin boundary can delegate platform-specific presentation (volumetric compositing, system hover effects, client-side spatial audio) while keeping gameplay simulation engine-native, and it exposes concrete **shader portability** and **early-maturity** constraints that matter before committing any Godot-hosted arcade shell to RealityKit.

## Repository Profile & Maturity Signals

- **License & Governance**: MIT license under Apple's official GitHub organization (`apple/plugins-for-godot`), with 4 contributors (`nnebel-apple`, `oPinon` / Olivier Pinon, `kelwyng`, `jchaintron-apple` / Julien Chaintron @Apple), 118 stars, and 16 forks as of late December 2026.
- **Release Cadence**: Initial public release commit (`f74f56a`) landed roughly six months before December 2026, followed by **`GodotRealityKit and GodotPHASE 1.1.0`** roughly four months before December 2026.
- **Showcase Adoption**: Godot's December 1, 2026 [Apple Vision Pro announcement](https://godotengine.org/article/godot-apple-vision-pro/) highlights M2 and M5 Vision Pro support and points to Blender Studio's `DOGWALK` port running via `GodotRealityKit`.
- **Active Stability Signal**: [Issue #10](https://github.com/apple/plugins-for-godot/issues/10) (filed November 6, 2026) documents `SkeletonLoader does not initialize on fresh install` around `GDREGISTER_RUNTIME_CLASS(RealitySceneTree)`, signaling that fresh-install GDExtension initialization paths still require pinning and smoke-testing on target Godot/Xcode pairs.

## `GodotRealityKit`: Replacing Godot's Renderer on visionOS

`GodotRealityKit` ([`godotrealitykit/README.md`](https://github.com/apple/plugins-for-godot/blob/main/godotrealitykit/README.md)) is a GDExtension that substitutes **RealityKit** for Godot's built-in renderer on visionOS while leaving gameplay simulation, scripting, and animation inside Godot. At runtime, it registers `RealitySceneTree` at `MODULE_INITIALIZATION_LEVEL_SCENE` so the scene tree drives RealityKit entities rather than Godot's Metal rendering server directly.

### Comparing the Three visionOS Presentation Modes

| visionOS Presentation Mode | Rendering Backend                            | Spatial Footprint                                                                     | Input Capabilities                                                           | RealityKit-Only Features                                                   |
| :------------------------- | :------------------------------------------- | :------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------- | :------------------------------------------------------------------------- |
| **Monoscopic Metal view**  | Godot Metal rendering driver on a 2D texture | Standard 2D visionOS window                                                           | Keyboard & classic game controller (no hand tracking or spatial controllers) | None                                                                       |
| **CompositorServices**     | Godot Metal rendering driver                 | Full XR (`ImmersiveSpace`)                                                            | Keyboard/controller + hand tracking & spatial controllers                    | None                                                                       |
| **`GodotRealityKit`**      | Apple RealityKit (`RealitySceneTree`)        | Shared-space **volumetric windows** (volumetric camera mode) or immersive experiences | visionOS spatial interaction + standard inputs                               | visionOS hover effects, custom nodes (e.g., `RealityPortalMeshInstance3D`) |

**Takeaway for ROC Arcade**: If a Godot-hosted ROC Arcade cabinet only needs a 2D flat-window viewport or a traditional full-takeover VR space, Godot's native Metal driver (monoscopic window or `CompositorServices`) avoids shader translation overhead. `GodotRealityKit` is specifically justified when a tabletop/shared-space **volumetric arcade cabinet** or native visionOS hover/portal integration is required.

### Shader Architecture & Failure Modes (`Rendering.md`)

[`godotrealitykit/documentation/Rendering.md`](https://github.com/apple/plugins-for-godot/blob/main/godotrealitykit/documentation/Rendering.md) imposes a strict authoring rule that directly affects cross-platform arcade shaders (CRT filters, dithering, custom retro post-processing):

1. **Godot GLSL text shaders are incompatible with `GodotRealityKit`**: Standard `.gdshader` text shaders cannot be executed directly by the RealityKit bridge.
2. **Godot Visual Shaders convert automatically**: Materials authored with Godot's Visual Shader graph (including triplanar shaders) are translated automatically to RealityKit equivalents.
3. **Sibling `.visualshader.tres` fallback convention**: When `GodotRealityKit` encounters a text shader on disk, it searches for a sibling resource named `<name>.visualshader.tres`.
   - If a valid sibling `.visualshader.tres` exists, `GodotRealityKit` substitutes it and emits a warning.
   - If the sibling file is missing—or if the text shader was authored **inline** inside a `.tscn`/`.tres` with no standalone resource path—`GodotRealityKit` reports the material as broken via an error.

**Authoring implication**: Any shared Godot arcade asset pipeline targeting both standard desktop/mobile Vulkan/Metal and `GodotRealityKit` must avoid inline `.gdshader` resources and either author materials in Visual Shader format from the start or maintain paired `<shader>.visualshader.tres` fallbacks alongside GLSL shaders.

## `GodotPHASE`: Apple Spatial Audio Across macOS, iOS, tvOS, and visionOS

`GodotPHASE` ([`godotphase/README.md`](https://github.com/apple/plugins-for-godot/blob/main/godotphase/README.md)) wraps Apple's **PHASE** spatial audio framework as a GDExtension for **macOS, iOS, tvOS, and visionOS**.

### Build & Export Pipeline

- **Prerequisites**: macOS with Xcode, **Godot `4.5+`**, and SCons (`brew install scons`).
- **Zero-touch Xcode framework wiring**: Installing the plugin registers the `PhaseManagerSingleton` autoload and adds an export plugin that automatically attaches `PHASE.framework`, `ModelIO.framework`, `Accelerate.framework`, and `AVFoundation.framework` to iOS and visionOS exports without manual Xcode project edits.

### Node & API Surface

- **`PHASEManager` (singleton)**: Manages audio engine lifecycle, exposes **12 built-in reverb presets** (such as `REVERB_PRESET_CATHEDRAL`), controls visionOS rendering mode, and reports `is_client_rendering_active()`.
- **`PHASEAudioStreamPlayer3D`**: Drop-in replacement for Godot's `AudioStreamPlayer3D` with three mixer types:
  - `Spatial` (default; required for geometry occlusion and reverb sends),
  - `Channel` (preserves 5.1/7.1 surround mixes),
  - `Ambient` (directional layering).
  - Supports independent, individually toggleable send levels defaulting to Direct Path `1.0`, Early Reflections `0.2`, and Late Reverb `0.2`.
- **`PHASEAudioListener3D`**: 3D listener node with optional `Head Tracking` on compatible Apple hardware. Even in visionOS client rendering mode—where the system supplies the listener pose—this node must still be present in the scene.
- **`PHASEOccluder3D`**: Mesh-based acoustic occlusion synced to PHASE every physics frame for moving geometry, with **6 material presets**: `cardboard`, `glass`, `brick`, `concrete`, `drywall`, and `wood`.

### visionOS Rendering Modes & Shared-Space Coordination

`GodotPHASE` supports three visionOS rendering modes:

- **`Automatic` (default)**: Inspects whether the active main loop is `GodotRealityKit`'s `RealitySceneTree`; if so, selects **`PHASERenderingModeClient`** so audio spatialization aligns cleanly with other apps in visionOS shared space, and otherwise falls back to **`PHASERenderingModeLocal`**.
- **`Enabled`**: Always forces `PHASERenderingModeClient`.
- **`Disabled`**: Always forces `PHASERenderingModeLocal`.

## Fit for ROC Arcade Catalog (`#28437`) & `doc/roc-arcade-program/`

- **Keep Roc game simulation pure and host-agnostic**: Just as `GodotRealityKit` isolates RealityKit behind a scene-tree host layer and `GodotPHASE` isolates Apple audio frameworks behind drop-in player/listener/occluder nodes, ROC Arcade games should emit abstract render/audio state across the Roc host ABI rather than coupling to Apple frameworks.
- **Shader portability gate for Godot-hosted arcade shells**: Retro arcade effects (scanlines, phosphor masks, palette swaps) written as inline `.gdshader` files will break under `GodotRealityKit`. If a future Vision Pro volumetric cabinet wrapper is built on Godot, enforce externalized shader resources with paired `.visualshader.tres` fallbacks or stay on `CompositorServices` / monoscopic Metal windows.
- **Spatial audio boundary vs. Rust audio graphs**: On Apple platforms, `GodotPHASE` gives hardware-integrated head tracking, occlusion, and shared-space client rendering out of the box, whereas a pure Rust ROC Arcade host relies on cross-platform real-time audio graphs (see [`firewheel-015-and-bevy-seedling-2025-2026...md`](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)). Keeping arcade sound triggers declarative (event IDs, 3D positions, material tags) allows a Rust host to route through Firewheel/Kira while a Godot Apple host can optionally route through `GodotPHASE`.
- **Cross-platform spatial container comparison**: Compare `GodotRealityKit`'s visionOS volumetric windows against Godot's Android XR **OpenXR Spatial Containers** highlighted in [Ready for XREAL AURA](https://godotengine.org/article/godot-xreal-aura-launch/) (Oct 28, 2026) when designing any shared-space XR cabinet UI.

## Related Catalog Entries

- [`godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md`](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md) — Godot 4.8 release cadence and Android/editor updates.
- [`godot-46-47-android-16kb-and-xr-vs-custom-rust-host.md`](./godot-46-47-android-16kb-and-xr-vs-custom-rust-host.md) — Evaluating Godot XR/mobile hosts against a custom Rust ROC Arcade host.
- [`godot-46-47-vulkan-mobile-and-android-xr-reference-shell.md`](./godot-46-47-vulkan-mobile-and-android-xr-reference-shell.md) — Vulkan mobile and Android XR reference shell patterns.
- [`libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md`](./libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md) — Embedding Godot as a library host for ROC Arcade starters.
- [`lovr-018-to-0191-2025-2026-mit-vulkan-openxr-jolt-physics-luau-tasks-raytracing-steam-audio-and-wasm-mobile-gaps-vs-love-12-and-godot-xr-for-roc-arcade-2026.md`](./lovr-018-to-0191-2025-2026-mit-vulkan-openxr-jolt-physics-luau-tasks-raytracing-steam-audio-and-wasm-mobile-gaps-vs-love-12-and-godot-xr-for-roc-arcade-2026.md) — Lightweight OpenXR + Steam Audio comparison against Godot XR.
- [`firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md`](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md) — Cross-platform Rust real-time audio graph alternative to Apple-only PHASE.

## Follow-Up Research Queue

1. **OpenXR Spatial Containers (Android XR / XREAL AURA) vs. `GodotRealityKit` Volumetric Windows**: Compare shared-space windowing, input models, and shader portability across Apple visionOS and Android XR for tabletop/shared-space arcade cabinets.
2. **Dolphin Progress Report: Release `2612`** (December 2026 holiday release): Capture full release notes once the `dolphin-emu.org/blog/` post is indexed.
3. **Batocera `44` "Malachite"** (Nov 17, 2026): Audit against existing Batocera catalog coverage for `481` changes, RPCS3 `.squashfs` / ShadPS4 `.zar` toolboxes, Steam Controller 2026 support, Hikaru/Gaelco moved to Odin, Flycast `v2.7`, and GroovyMAME `0.289`.

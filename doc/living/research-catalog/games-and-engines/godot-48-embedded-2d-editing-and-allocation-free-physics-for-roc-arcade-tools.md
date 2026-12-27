# Starter Draft: Godot 4.8 Live Embedded 2D Editing & Allocation-Free Physics Patterns for ROC Arcade Tools

- **Slug**: `godot-48-embedded-2d-editing-and-allocation-free-physics-for-roc-arcade-tools`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [Godot 4.8 (Dec 2026 Refresh)](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- **Related Articles**:
  - [Godot 4.6/4.7 Android 16 KB & XR vs. Custom Rust Host](./godot-46-47-android-16kb-and-xr-vs-custom-rust-host.md)
  - [ROC Arcade Tilemap Schema & Hot-Reload Starter](./roc-arcade-tilemap-schema-and-hot-reload-starter.md)

## Evaluation Scope

Extract concrete host-ABI and tooling lessons from **Godot `4.8`** (Dec 2026) for **ROC Arcade (`#28437`)** and **id**:

- **Caller-Owned Physics Query Buffers**: Mirror Godot `4.8`'s allocation-free raycast/shape query objects in any ROC Arcade collision helper API so 60 Hz steps stay zero-allocation.
- **Embedded 2D Live Inspector**: Evaluate an embedded live-edit overlay (frametime HUD + live transform/pivot tweak + per-line VCS-friendly scene/level serialization) for rapid ROC Arcade cartridge authoring.

## Open Questions to Verify in Next Pass

1. **VCS-Friendly Level Format**: Compare per-line sorted property serialization (Godot `4.8` `.tscn`) against canonical JSON/LDtk/Roc data literals for clean Git diffs across agent-authored levels.
2. **Android Toolchain Automation**: Audit whether Godot `4.8`'s auto-SDK/Gradle recovery pattern can be replicated as a Nix/justfile bootstrap command for our Android shell.

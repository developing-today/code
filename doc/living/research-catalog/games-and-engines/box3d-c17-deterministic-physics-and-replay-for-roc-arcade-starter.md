# Box3D C17 Deterministic Physics & Replay for ROC Arcade (Starter Draft)

- **Slug**: `box3d-c17-deterministic-physics-and-replay-for-roc-arcade-starter`
- **Category**: Deterministic Physics & Multi-Platform Packaging
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Box3D (C17 Deterministic 3D Physics) & Godot 4.6–4.7 Multi-Platform GDExtension Packaging (2026)](./box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Extract portable determinism and packaging lessons from `box3d-godot` for ROC Arcade:

1. **Replay-First Simulation Contract**: Pair deterministic physics steps with compact input/state recording so CI golden replays and rollback netplay share one harness.
2. **Debug/Release Artifact Gate**: Validate all 5 platform binaries (`template_debug` + `template_release` equivalents) in CI before publishing extensions or host shells.

# KAPLAY `v4000` Component Ergonomics & Strict Scenes vs. ROC Arcade Cartridge API

- **Slug**: `kaplay-v4000-ergonomics-vs-roc-arcade-starter`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [KAPLAY (`v3001` → `v4000.0.0-alpha.28`, 2024–Dec 2026) Deep Dive](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)
  - [FamiStudio `4.5.5` NES Sound Engine vs. Furnace Tracker & Kira](./famistudio-455-nes-sound-engine-vs-furnace-tracker-and-kira-for-roc-arcade-chiptune-2026.md)

## API Comparison Sketch

| Ergonomic Pattern     | KAPLAY `v4000-alpha.28`                                                        | ROC Arcade Target (`#28437`)                                                    |
| :-------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------------------------------ |
| **Scene Transitions** | `kaplayTypes<Opt<{ scenes, strictScenes: true }>>()` compile-time checked args | Roc tagged union `Scene` state machine (exhaustive pattern matching by default) |
| **Loop Determinism**  | `system(..., [SystemPhase.AfterFixedUpdate])`                                  | Pure fixed-timestep `step : State, Input -> State` host contract                |
| **Crash Diagnostics** | On-canvas blue crash screen catching object-creation errors                    | Host overlay displaying panic/trap + last deterministic input seed              |
| **Build-Time Assets** | `repack: false` pre-packed sprite atlases                                      | Pre-baked cartridge asset table inside read-only bundle                         |

## Actionable Adoption Ideas

1. Adopt KAPLAY's **`fakeMouse()` virtual cursor** pattern in ROC Arcade's shared UI layer so every cartridge works identically with mouse, touch, and gamepad D-pad/stick navigation.
2. Add an on-canvas **structured error/trap overlay** to the ROC Arcade web/Android host so cartridge faults never silently freeze a blank canvas.

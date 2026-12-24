# Bevy 0.19 BSN, Headless glTF & bevy_ggrs 0.22 for ROC Arcade (Starter Draft)

- **Slug**: `bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter`
- **Category**: Rust Arcade Host Shell & Rollback CI
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Bevy 0.19 (June 2026): BSN, Resources-as-Components, Render-Graph-as-Systems, GPU Clustering & bevy_ggrs 0.22.0](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Evaluate Bevy `0.19` + `bevy_ggrs 0.22.0` as a reference native/Wasm host shell for ROC Arcade:

1. **BSN + Feathers Cabinet Shell**: Prototype a minimal cabinet menu using `bsn!`, graduated Feathers widgets, `EditableText`, and official App Settings persistence.
2. **Headless `SyncTest` CI Gate**: Run `bevy_ggrs 0.22.0` `Session::SyncTest` headlessly (leveraging `0.19`'s renderer-free `bevy_gltf` and decoupled `audio` feature) to catch rollback desyncs in CI.

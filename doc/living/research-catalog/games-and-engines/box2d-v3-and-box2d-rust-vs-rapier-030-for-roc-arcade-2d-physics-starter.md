# Box2D v3 & `box2d-rust` vs Rapier 0.30 for ROC Arcade 2D Physics (Starter Draft)

- **Slug**: `box2d-v3-and-box2d-rust-vs-rapier-030-for-roc-arcade-2d-physics-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft — queued for `r2` benchmark & determinism test)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [Box2D v3.0–v3.1+ & `box2d-rust` C11 SIMD & Determinism](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)
  - [Rapier 0.27–0.30 Rust Physics & Enhanced Determinism](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
  - [GGPO Rollback Netcode Determinism & Snapshot Costs](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)

## Research Questions for `r2`

1. **Cross-Platform Hash Verification**: Verify `box2d-rust 1.4.0` vs. `rapier2d` (`enhanced-determinism`) produce identical state hashes across Linux x86_64, Android ARM64, and `wasm32-unknown-unknown` for a 60 Hz pinball/brick-breaker test scene.
2. **Rollback Snapshot Footprint**: Compare world-snapshot serialization speed and byte size between Box2D v3's experimental snapshot format and Rapier `postcard` snapshots for 8-frame GGPO rollback budgets.
3. **Binary Size**: Measure `.wasm` size delta of `box2d-rust` vs. `rapier2d` in a minimal ROC Arcade host shell.

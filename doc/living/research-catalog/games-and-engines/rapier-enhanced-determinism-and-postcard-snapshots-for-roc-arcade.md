# Starter Draft: `Rapier 2D` (`enhanced-determinism`) & `postcard` Snapshots for `ROC Arcade`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
  - [ggrs-blake3-checksum-desync-harness-for-roc-arcade.md](./ggrs-blake3-checksum-desync-harness-for-roc-arcade.md)

## Goal

Benchmark `rapier2d` (`v0.30+`, `enhanced-determinism` feature, `PhysicsWorld`) serialized with `postcard` and hashed with `BLAKE3` across `x86_64`, `aarch64` (Android), and `wasm32-unknown-unknown` to verify zero-desync rollback netplay for `ROC Arcade`.

## Open Questions for `r2`

1. What is the per-frame `postcard` snapshot byte size and serialize/deserialize time for a 200-collider 2D arcade arena?
2. Does `rapier2d` `enhanced-determinism` produce bit-identical `BLAKE3` hashes across x86_64 Linux, ARM64 Android, and browser `wasm32` over 10,000 ticks?
3. When should a `ROC Arcade` game drop down to pure integer fixed-point math instead of `rapier2d`?

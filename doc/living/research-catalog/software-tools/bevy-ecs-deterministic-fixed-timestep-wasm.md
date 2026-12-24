# Bevy ECS: Deterministic Fixed-Timestep Simulation, WebGPU & Wasm32 Portability

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Scope & Why It Matters

**Bevy** is a data-driven Rust ECS engine widely used with **GGRS** and **Matchbox** for browser-native rollback multiplayer demos ([gschup/ggrs](https://github.com/gschup/ggrs)). Evaluating Bevy's `FixedUpdate` schedule, entity/component rollback snapshotting, WebGL2/WebGPU rendering backends, and Wasm32 binary size trade-offs provides a concrete benchmark for comparing heavyweight Rust ECS engines against lean Roc/WASM-4-style arcade hosts in `#28437`.

## Research Questions for `r2` Promotion

1. **Schedule Ordering & Cross-Platform Determinism**: Verify system-ordering guarantees, parallel executor pitfalls, and deterministic physics (`avian`/`rapier` fixed-step) across x86_64, ARM64 Android, and `wasm32-unknown-unknown`.
2. **Component Snapshot Ergonomics**: Analyze `bevy_ggrs` rollback component cloning costs vs. flat state structs.
3. **Wasm32 Bundle Size & Mobile Cold Start**: Measure stripped `wasm-opt` + Brotli payload sizes and WebGPU vs. WebGL2 fallback behavior on mobile browsers.

## Related Catalog Entries

- [GGPO & GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)
- [WASM-4 & TIC-80 Fantasy Console Architectures](../software-tools/wasm4-tic80-fantasy-console-architectures.md)
- [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## Initial Sources

- [gschup/ggrs — Bevy Rollback Demo & Integration (GitHub)](https://github.com/gschup/ggrs)

---
slug: ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026
title: "GGPO Rollback Netcode Architecture (2026): Determinism Contracts, 6-Frame 100 ms Rewind Budgets & Audio/Particle Pitfalls"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md
  - wasm-4-fantasy-console-64kb-cartridge-and-automatic-rollback-netplay-2026.md
---

# `GGPO` Rollback Netcode Architecture (2026): Determinism Contracts, `6`-Frame `100 ms` Rewind Budgets & Audio/Particle Pitfalls

## Summary

**`GGPO`-style peer-to-peer rollback netcode** remains the gold standard for arcade, fighting, and input-precise multiplayer games because it preserves **zero-delay offline-feeling local controls**—trading delay-based mushiness for brief state-restoration corrections (`~2` frames at `30 ms`, `~6` frames at `100 ms` at `60 Hz`). As `GGPO`'s own documentation stresses, **the rollback loop itself is mechanical; the entire engineering challenge is building a strictly deterministic, cheaply snapshottable simulation from day one**.

## Architecture & Evolution

- **Per-Frame Rollback Loop (`60 Hz`, `16.7 ms` Frame Budget)**:
  1. **Predict**: Assume remote players repeat their last known input (players hold/repeat inputs far more frames than they change them).
  2. **Simulate & Render Immediately**: Advance local state with real local input + predicted remote input (zero added local lag) and save a state snapshot.
  3. **Compare on Arrival**: When real remote input arrives late (`30 ms` ≈ `2` frames, `100 ms` ≈ `6` frames), check against prediction.
  4. **Rollback & Resimulate**: On mismatch, restore the snapshot from the divergence frame and resimulate every intervening frame **headless (no rendering)** inside a single frame tick before drawing.
- **Three Classic Determinism Breakers**:
  1. **Floating-Point Drift**: Cross-CPU/compiler float variations desync peers; many rollback engines mandate **fixed-point math**.
  2. **Unseeded / Host-Time RNG**: All randomness must derive from a shared, replayable deterministic PRNG stored inside the snapshot.
  3. **Wall-Clock / Variable-Timestep Logic**: Physics must run strictly on fixed integer ticks (`1/60 s`).

## Design Trade-Offs & Failure Modes

- **Retrofitting Cost Is Extreme**: NetherRealm's first rollback implementation ran `~30 ms` per frame (breaking the `16.7 ms` 60 Hz budget) and required roughly **7–8 engineer-years** to ship when retrofitted onto an existing engine (`Edgegap`, Sep 25, 2026).
- **Audio & Particle Double-Triggers**: Rewinding simulation frames without separating presentation events causes sound effects and particles to stutter or replay on every correction.
- **Silent Desyncs**: Any uncaptured global variable or hash-map iteration nondeterminism causes peers to diverge permanently.

## Cross-Platform, Wasm & Android Implications

- Running headless resimulation inside Wasm or native Android requires tight CPU headroom (simulating `6+` ticks inside `< 16.7 ms` alongside rendering) and periodic state-checksum exchange to detect desyncs early.

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade Day-1 Advantage**: Design a **[fixed-point determinism & audio/particle decoupling contract for `#28437` ROC Arcade](roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)** now—while every game is pure functional Roc (`step : Model, Input -> (Model, List Event)`)—so rollback costs weeks instead of years.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Rollback predict/simulate/compare/resimulate loop, `16.7 ms` 60 Hz budget (`30 ms` ≈ 2 frames, `100 ms` ≈ 6 frames), three determinism breakers (floating-point drift, unseeded RNG, frame-rate-dependent logic), audio/particle rewind handling, and NetherRealm's cited `~30 ms` initial frame cost / `7–8` engineer-year retrofit effort are verified from `edgegap.com` (Sep 25, 2026) and `crux.supercraft.host`.

## Primary Citations

- [Edgegap — Rollback Netcode: How It Works and What It Costs (Sep 25, 2026)](https://edgegap.com/glossary/rollback-netcode)
- [Crux — Rollback Netcode Explained: Determinism, Snapshots & `GGPO`](https://crux.supercraft.host/blog/rollback-netcode-explained/)

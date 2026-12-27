# FLOCK1 cross-solver comparison

This standalone headless package runs the checked-in Rapier and Avian fixtures
for the same 260-tick prefix of the shared 256-row FLOCK1 tape (seed 7). Each
fixture retains its own exact replay oracle; the comparison reports physical
measurements rather than comparing solver state.

The machine-readable JSON includes finite-state status, maximum resting
penetration normalized by the 1 m body height, contact start/stop and sleep/wake
event counts, peak projectile speed in m/s, dual-wall-contact ticks, and the
Avian-minus-Rapier measurements. In particular, the zero Avian dual-wall ticks
and nonzero Rapier value remain visible. Bounds are asserted per backend. No
bitwise cross-solver parity, portable checkpoint, or production peer handoff is
established.

From the repository root:

```sh
cargo test --locked --manifest-path pkgs/id/examples/flock-comparison/Cargo.toml
cargo run --locked --manifest-path pkgs/id/examples/flock-comparison/Cargo.toml
```

# Flock Rapier replay slice

This is the first independent contact/replay test for #22773. It consumes the
checked-in `flock-roc/migration.flock` trace from #22762 and maps each row's
bounded wind vector to a projectile impulse. At tick 220 the same policy
trace also supplies an impulse that wakes a resting body. It does not invoke
the Roc compiler or a network transport.

The separate example package pins Rapier 2D 0.36.1 and its `enhanced-determinism`,
`serde-serialize`, `block-solver`, `dim2`, `f32`, and `std` features. Bodies
are inserted in this order: ground, lower wall, upper wall, stack bottom to
top, resting body, projectile. The scene uses meters, gravity `(0, -9.81)`,
a 1/60 second timestep, 8 solver iterations, one PGS and stabilization
iteration, and one CCD substep. The fast projectile has CCD enabled. Policy
impulse components are bounded to 160.

The oracle runs 260 ticks uninterrupted and compares that result with a
second run checkpointed after tick 160 and resumed for the next 100 ticks.
It compares exact ordered body state, serialized Rapier world state,
contact-start/stop events, and sleeping/waking application events. The test
also asserts that the projectile reaches the two wall colliders together and
that the resting body sleeps before the policy wakes it.

The checkpoint uses Rapier serialization for same-build replay. Rapier
documents its snapshot format as version/build-specific; this checkpoint is
not a durable ID format and this slice does not claim cross-engine parity or
a live authority handoff. Those remain in #22773's later slices.

From the repository root:

```sh
cargo test --manifest-path pkgs/id/examples/flock-rapier-replay/Cargo.toml --locked
```

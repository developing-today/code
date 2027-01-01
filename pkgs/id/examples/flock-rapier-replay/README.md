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
nix develop ./pkgs/id --command cargo test --manifest-path pkgs/id/examples/flock-rapier-replay/Cargo.toml --locked
```

## Public API, constants, and dependency pins

Verified against `Cargo.toml` (`id-flock-rapier-replay`, Rust edition 2024)
and `src/lib.rs`:

- **Pinned dependencies**: `rapier2d = "=0.36.1"` and
  `bincode = "=2.0.1"` (with `serde`).
- **Bincode decode boundary**: `Replay::resume` checks the input against
  `MAX_CHECKPOINT_BYTES` (1 MiB) before decoding with bincode 2's
  `config::standard()`, then rejects trailing bytes.
- **Constants**: `POLICY_TRACE`, `FIXED_DT = 1.0 / 60.0`,
  `CHECKPOINT_TICK = 160`, `REPLAY_TICKS = 100`, `TOTAL_TICKS = 260`,
  `MAX_POLICY_WIND = 8`, and `MAX_IMPULSE_COMPONENT = 160`
  (`MAX_POLICY_WIND * 20`), plus internal `RESTING_BODY_WAKE_TICK = 220` and
  `MAX_CHECKPOINT_BYTES = 1024 * 1024` (1 MiB).
- **Replay controller (`Replay`)**: `from_shared_policy(seed: u64)`, `step`,
  `run_to(end_tick: u32)`, `checkpoint() -> Result<Vec<u8>, String>`,
  `resume(bytes: &[u8])`, `body_states() -> Vec<BodyState>`,
  `application_events() -> &[ApplicationEvent]`, and `tick() -> u32`.
- **Comparison & event types**:
  `comparison_metrics() -> Result<ComparisonMetrics, String>`,
  `EventKind::{ContactStarted, ContactStopped, BodySlept, BodyWoke}`,
  `ApplicationEvent { tick, kind, first, second }`, and
  `BodyState { id, x, y, rotation, velocity_x, velocity_y, angular_velocity, sleeping }`.

## Host ABI & Platform Contract

- Runs directly as a standalone native Rust library/test crate
  (`id-flock-rapier-replay`, `Cargo.toml`, `src/lib.rs`) consuming the
  checked-in `../flock-roc/migration.flock` trace; invokes no Roc compiler,
  `plaza_*` / `web_*` Wasm exports, or `roc-stdio` callbacks.
- Distinct from the guest host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1` in
  [`../roc-world/platform.roc`](../roc-world/platform.roc), or 15 in
  [`../roc-world/platform-pure.roc`](../roc-world/platform-pure.roc)),
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + linear `memory`, `web_abi_version() -> 1` in
  [`../roc-web-wasm/platform.roc`](../roc-web-wasm/platform.roc)), and
  [`../roc-stdio/README.md`](../roc-stdio/README.md) (native `x64musl`
  3-callback stdio in [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc)),
  and omits guest `wants` capability negotiation
  ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including this Rapier 2D replay example) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).

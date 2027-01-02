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
nix develop ./pkgs/id --command cargo test --locked --manifest-path pkgs/id/examples/flock-comparison/Cargo.toml
nix develop ./pkgs/id --command cargo run --locked --manifest-path pkgs/id/examples/flock-comparison/Cargo.toml
```

## Public API, report schema, and test bounds

Verified against `Cargo.toml` (`id-flock-comparison`, Rust edition 2024),
`src/lib.rs`, and `src/main.rs`:

- **Entrypoint**: `pub fn compare() -> Result<ComparisonReport, String>`.
- **`ComparisonReport` fields**: `schema` (`"flock-solver-comparison/v1"`),
  `trace` (`"FLOCK1:shared-256-row-policy;seed=7;tick-prefix=260"`),
  `ticks` (`260`), `normalization`, `rapier`, `avian`, `differences`, and
  `limitations`.
- **`SolverReport` fields**: `finite_state`,
  `max_normalized_resting_penetration`, `contact_start_count`,
  `contact_stop_count`, `sleep_event_count`, `wake_event_count`,
  `peak_projectile_speed_m_per_s`, and `dual_wall_contact_ticks`.
- **`MeasurementDifferences` fields**:
  `contact_start_count_avian_minus_rapier`,
  `wake_event_count_avian_minus_rapier`,
  `dual_wall_contact_ticks_avian_minus_rapier`, and
  `peak_speed_m_per_s_avian_minus_rapier`.
- **Per-backend bounds (`assert_solver_bounds`)**: `finite_state == true`,
  `max_normalized_resting_penetration` in `0.0..=0.1`
  (`MAX_NORMALIZED_RESTING_PENETRATION`), `contact_start_count` in `4..=128`
  (`MIN_CONTACT_STARTS..=MAX_CONTACT_EVENTS`), `contact_stop_count <= 128`,
  `sleep_event_count >= 1`, `wake_event_count >= 1` (`MIN_WAKE_EVENTS`), and
  `peak_projectile_speed_m_per_s` in `20.0..=10_000.0` m/s
  (`MIN_PEAK_SPEED..=MAX_PEAK_SPEED`).
- **Unit tests (`src/lib.rs`)**: 2 `#[test]` checks —
  `shared_trace_reports_bounded_backend_specific_invariants` and
  `named_oracle_rejects_non_finite_states_and_excess_penetration`.

## Host ABI & Platform Contract

- Pure native Rust physics comparison harness (`id-flock-comparison`, Rust
  edition 2024; [`Cargo.toml`](Cargo.toml), [`src/lib.rs`](src/lib.rs))
  depending on `id-flock-rapier-replay` (`../flock-rapier-replay`) and
  `id-flock-avian` (`../flock-avian`).
- Binds no Roc platform and invokes zero Wasm guest ABI exports — distinct
  from the 14-export [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md),
  the 16-export Plaza ABI v1 ([`../roc-world/ABI.md`](../roc-world/ABI.md)),
  and the 3-callback native `x64musl` and `arm64musl` stdio platform
  ([`../roc-stdio/platform.roc`](../roc-stdio/platform.roc)), and
  participates in no capability `wants` negotiation
  ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) /
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

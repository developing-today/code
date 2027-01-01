# ID Docs-vs-Code Drift Audit: Slice 44 (`id-bevy-bridge` and `id-bevy-presenter` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b14` (Series 2; refreshed at `9a5b43f973`; re-audited in `b262`)
- **Base SHA:** `9a5b43f97336ddd118bd163e8189efdade200104` (prior verification `c0f75384b58a642742537eae175b32c6f73a91a1`, initial `5ad5452046ca8044118de13b6a097f211e52209a`)
- **Audited crates:**
  - `pkgs/id/crates/id-bevy-bridge/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
  - `pkgs/id/crates/id-bevy-presenter/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

## Claim Table

| #   | Source doc                                                 | Claimed behavior / surface                                                                                                                              | Code / artifact evidence at base SHA                                                                                        | Verdict |
| --- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-bevy-bridge/Cargo.toml`                                | Depends on `bevy_ecs` only (pinned `=0.19.1`), never full `bevy` engine                                                                                 | Verified: `bevy_ecs = "=0.19.1"` (`Cargo.toml:22`), no `bevy` dependency                                                    | HOLDS   |
| 2   | `id-bevy-bridge/src/lib.rs`                                | Exports 7 modules covering Slices 1-3 (`fixture`, `intent`, `map`, `oracle`, `projection`, `schema`, `tail`)                                            | Exact match: `pub mod` declares all 7 modules (`src/lib.rs:43-49`) and no undocumented extras                               | HOLDS   |
| 3   | `id-bevy-bridge/src/map.rs` & `schema.rs`                  | `IdEntityMap`, `LocalOnly`, `BridgeSchema`, `DataClass`, `ComponentRule`, `PredicateRule` implement total fail-closed mapping                           | All symbols present in `src/map.rs` and `src/schema.rs`                                                                     | HOLDS   |
| 4   | `id-bevy-bridge/src/projection.rs` & `tail.rs`             | Atomic `apply_position`, `AppliedPosition`, `JournalSet`, `InputSet`, `LagBudget`, `JournalTail`, `JournalLag`, `JournalHalt`                           | All symbols present in `src/projection.rs` and `src/tail.rs`                                                                | HOLDS   |
| 5   | `id-bevy-bridge/src/oracle.rs`                             | Replay oracle `check_replay`, `canonical_state`, `CanonicalState`, `Divergence`, exercised by `tests/replay_oracle.rs`                                  | All symbols present in `src/oracle.rs` and `tests/replay_oracle.rs` exists (549 lines)                                      | HOLDS   |
| 6   | `id-bevy-presenter/Cargo.toml`                             | Layers full `bevy = "0.19"` (`default-features = false`) on top of `id-bevy-bridge` and `id-caps`; binary `id-bevy-presenter` at `src/main.rs`          | Verified in `pkgs/id/crates/id-bevy-presenter/Cargo.toml:24,45`                                                             | HOLDS   |
| 7   | `id-bevy-presenter/src/lib.rs`                             | Exports 7 modules (`app`, `focus`, `host`, `journal_store`, `provider`, `remote`, `world_host`) plus top-level `Session` and `run_script`               | Exact match: all 7 `pub mod` declarations (`src/lib.rs:29-35`), `pub struct Session` (`:190`), `pub fn run_script` (`:316`) | HOLDS   |
| 8   | `id-bevy-presenter/src/provider.rs`                        | Provider face exposes `Surface`, `device_manifest`, `SurfaceGrants`, `render_granted`, `input_granted`, `audio_granted`                                 | All symbols present in `src/provider.rs`                                                                                    | HOLDS   |
| 9   | `id-bevy-presenter/src/world_host.rs` & `journal_store.rs` | Host posture (Slice 5, `#13706`) exposes `EmbeddedHost`, `HostSettings`, `WorldRules`, `JournalStore`, `JOURNAL_FORMAT`, `DEFAULT_COMPACTION_THRESHOLD` | All symbols present in `src/world_host.rs` and `src/journal_store.rs`, exercised by `tests/world_host_e2e.rs` (320 lines)   | HOLDS   |

## Drifts to Follow Up

None. All 9 checked claims across `id-bevy-bridge` and `id-bevy-presenter` hold against `HEAD` at `9a5b43f97336ddd118bd163e8189efdade200104`.

## Schedule-registry cross-reference

Recurring ID check, documentation, nightly e2e, and drift-census jobs adjacent to this crate docs-vs-code drift audit slice are tracked in [doc/fleet-schedule-registry.md](../../fleet-schedule-registry.md):

- **Surface 4 (GitHub Actions schedules):**
  - `id-check.yml` (`41 8 * * *` daily UTC + `workflow_dispatch`).
  - `id-docs.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `id-e2e-nightly.yml` (`23 7 * * *` daily UTC + `workflow_dispatch`).
  - `drift-census.yml` (`17 8 * * *` daily UTC + `workflow_dispatch`).

## Current-main verification and living-spec pointers

Verified at `9a5b43f97336ddd118bd163e8189efdade200104` (2027-01-01T22:31:00Z, `compiled_by_producer: false` / `statically_audited_only`):

- **Holding `id-bevy-bridge` & `id-bevy-presenter` contract (`9` holds | `0` drifted | `0` unverifiable)**: [`pkgs/id/crates/id-bevy-bridge/Cargo.toml`](../../../pkgs/id/crates/id-bevy-bridge/Cargo.toml) keeps `bevy_ecs = "=0.19.1"` (`:22`, no full `bevy` dependency), [`pkgs/id/crates/id-bevy-bridge/src/lib.rs`](../../../pkgs/id/crates/id-bevy-bridge/src/lib.rs) exports all `7` modules (`:43-49`), [`pkgs/id/crates/id-bevy-bridge/tests/replay_oracle.rs`](../../../pkgs/id/crates/id-bevy-bridge/tests/replay_oracle.rs) holds at `549` lines, [`pkgs/id/crates/id-bevy-presenter/src/lib.rs`](../../../pkgs/id/crates/id-bevy-presenter/src/lib.rs) exports all `7` modules (`:29-35`) plus `Session` (`:190`) and `run_script` (`:316`), and [`pkgs/id/crates/id-bevy-presenter/tests/world_host_e2e.rs`](../../../pkgs/id/crates/id-bevy-presenter/tests/world_host_e2e.rs) holds at `320` lines.
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).

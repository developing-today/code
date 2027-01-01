# ID Docs Drift Audit — Slice 19: Design (Hosted, Shapes, Residency, Archive, Scale)

- **Snapshot commit**: `1b93b986bf18217d0c3c6d4c06e849bc0998e9ce` (prior snapshot `bf04838c05d9d2403a3ef2c133e297e4e6daa739`)
- **Generated (UTC)**: `2026-12-31T16:36:00Z` (prior `2026-12-28T18:00:22Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`1b93b986bf`, 2026-12-31 UTC):** Re-audited statically against `1b93b986bf18217d0c3c6d4c06e849bc0998e9ce` (`compiled_by_producer: false`). All 6 claims (`DHS-01`–`DHS-06`) continue to **hold** with exact live line offsets (`boundaries.rs:9-20,53-79`, `host_drill.rs:690,1341`, `world/mod.rs:258,261`, `idset.rs:115`).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/design/hosted-editions.md`, `pkgs/id/book/design/hosting-shapes.md`, `pkgs/id/book/design/residency-jurisdiction.md`, `pkgs/id/book/design/world-archive-contract.md`, `pkgs/id/book/design/scale-hardening.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `6` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                    | Claim summary                                                                                                                                    | Code `file:line` (symbol)                                                                                           | Verdict   | Disposition / Notes                                                                                    |
| -------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- | --------- | ------------------------------------------------------------------------------------------------------ |
| `DHS-01` | `pkgs/id/book/design/hosted-editions.md:61`        | The hosted worker binding ceremony ships in native code at `pkgs/id/src/hosted_binding.rs`                                                       | `pkgs/id/src/hosted_binding.rs:1`                                                                                   | **holds** | Exact match: `pkgs/id/src/hosted_binding.rs` exists in the root crate.                                 |
| `DHS-02` | `pkgs/id/book/design/hosting-shapes.md:3`          | Design record only: no shape checker, shape enum, or per-shape obligation type exists in any crate today (#18848)                                | `pkgs/id/crates/ (design-only disclaimer)`                                                                          | **holds** | Explicitly marked as unshipped design record (`#18848`).                                               |
| `DHS-03` | `pkgs/id/book/design/residency-jurisdiction.md:41` | TOML server config carries `[residency]` and `[[boundaries]]` tables owned by `crates/id-cli/src/server_config/boundaries.rs` (#8851)            | `pkgs/id/crates/id-cli/src/server_config/boundaries.rs:9-20,53-79` (`Boundaries`)                                   | **holds** | Exact match: `[residency]`, `[[residency.planes]]`, and `[[boundaries]]` are owned by `boundaries.rs`. |
| `DHS-04` | `pkgs/id/book/design/world-archive-contract.md:3`  | Archive deletion and restore refusal ship as `id-worlds::host_drill::delete_world` and test `archive_delete_restore_refused_full_cycle` (#18856) | `pkgs/id/crates/id-worlds/src/host_drill.rs:690,1341` (`delete_world`, `archive_delete_restore_refused_full_cycle`) | **holds** | Exact match on both the public function and the full-cycle refusal test.                               |
| `DHS-05` | `pkgs/id/book/design/scale-hardening.md:82`        | The codified participant cap is 256 (`WorldLimits::default().participants` in `crates/id-worlds/src/world/mod.rs`)                               | `pkgs/id/crates/id-worlds/src/world/mod.rs:258,261` (`WorldLimits::default`)                                        | **holds** | Exact match: `participants: 256` in `impl Default for WorldLimits`.                                    |
| `DHS-06` | `pkgs/id/book/design/scale-hardening.md:88`        | Waiting-pool / ID-set length limit default is `8,192` and adversarial refusal suite ships at `pkgs/id/tests/world_dos.rs`                        | `pkgs/id/crates/id-events/src/idset.rs:115` (`LENGTH_LIMIT = 8192`); `pkgs/id/tests/world_dos.rs`                   | **holds** | Exact match on `8192` cap and `world_dos.rs` suite.                                                    |

## Re-runnable Verification Method

```bash
test -f pkgs/id/src/hosted_binding.rs && echo OK
grep -n 'pub struct Boundaries' pkgs/id/crates/id-cli/src/server_config/boundaries.rs
grep -n 'pub async fn delete_world\|archive_delete_restore_refused_full_cycle' pkgs/id/crates/id-worlds/src/host_drill.rs
grep -n 'participants: 256' pkgs/id/crates/id-worlds/src/world/mod.rs
grep -n 'LENGTH_LIMIT' pkgs/id/crates/id-events/src/idset.rs
```

## Notes

- All 6 checkable shipped-status claims across the five hosting/residency/archive/scale design chapters match live code cleanly at `1b93b986bf`.

## Current-main verification and living-spec pointers

Verified at `1b93b986bf18217d0c3c6d4c06e849bc0998e9ce` (2026-12-31 UTC):

- **Holding caps**: `WorldLimits::default()` sets `participants: 256` in [`pkgs/id/crates/id-worlds/src/world/mod.rs`](../../../pkgs/id/crates/id-worlds/src/world/mod.rs) (lines `258`, `261`) and `LENGTH_LIMIT = 8192` holds in [`pkgs/id/crates/id-events/src/idset.rs`](../../../pkgs/id/crates/id-events/src/idset.rs) (line `115`).
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).

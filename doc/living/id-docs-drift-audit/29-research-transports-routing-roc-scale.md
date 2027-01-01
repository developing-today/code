# ID Docs Drift Audit — Slice 29: Research Part 9 (Transports, Routing, Roc, Scale)

- **Snapshot commit**: `b3de690f3d896ca035870ac89f0bf37370a66e40` (prior snapshot `a50b4008451fe3a546f9d844d3752f12407415e4`)
- **Generated (UTC)**: `2027-01-01T14:06:00Z` (prior `2027-01-01T02:36:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`b3de690f3d`, 2027-01-01 UTC):** Re-audited statically against `b3de690f3d896ca035870ac89f0bf37370a66e40` (`compiled_by_producer: false`). `id-transport-nats`, `world_session/mod.rs` (`RS9-01`), `examples/roc-world/platform.roc` (`RS9-03`), and `participants: 256` in `WorldLimits::default` (`RS9-04`, `pkgs/id/crates/id-worlds/src/world/mod.rs:258,261`) continue to **hold**. Updated Surface 4 schedule-registry cross-reference to reflect `98/98` scheduled workflows registered across `193` `.github/workflows/` files (including `.github/workflows/id-mark-assets.yml` at `doc/fleet-schedule-registry.md:843`).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-transports.md`, `pkgs/id/book/research/roadmap-routing.md`, `pkgs/id/book/research/roc.md`, `pkgs/id/book/research/scale.md`
- **Total checkable behavioural/structural claims extracted**: 4
- **Verdicts**: `3` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                      | Claim summary                                                                                                                                 | Code `file:line` (symbol)                                                                              | Verdict          | Disposition / Notes                                                                                                                    |
| -------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `RS9-01` | `pkgs/id/book/research/research-transports.md:13,31` | `crates/id-transport-nats` landed (#19457) and `crates/id-worlds/src/world_session/mod.rs` defines the transport-neutral world session driver | `pkgs/id/crates/id-transport-nats/Cargo.toml:1`, `pkgs/id/crates/id-worlds/src/world_session/mod.rs:1` | **holds**        | Exact match: both `id-transport-nats` and `world_session/mod.rs` exist in the workspace.                                               |
| `RS9-02` | `pkgs/id/book/research/roadmap-routing.md:44`        | Records SHA-256 provenance of the historical issue-map JSON snapshot                                                                          | `N/A (historical routing note)`                                                                        | **unverifiable** | Point-in-time routing provenance note; no live code constant asserted.                                                                 |
| `RS9-03` | `pkgs/id/book/research/roc.md:26`                    | Checked-in Roc platform exposes versioned `plaza_*` interface and `roc_*` internal host adapter symbols                                       | `pkgs/id/examples/roc-world/platform.roc:1`                                                            | **holds**        | Verified: `examples/roc-world/platform.roc` ships in tree; provider registry count at L36 is explicitly pinned to an earlier revision. |
| `RS9-04` | `pkgs/id/book/research/scale.md:5,31`                | Historical November 23 benchmark tables (reconciled 2026-11-30) recording 256-member hot-world cap                                            | `pkgs/id/crates/id-worlds/src/world/mod.rs:258,261` (`participants: 256`)                              | **holds**        | Benchmark tables are explicitly marked historical; the 256-participant cap matches `WorldLimits::default()`.                           |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-transport-nats/Cargo.toml && test -f pkgs/id/crates/id-worlds/src/world_session/mod.rs && echo OK
```

## Notes

- NATS transport crate, transport-neutral world session driver, and Roc platform paths hold cleanly.

## Fleet Schedule Governance Cross-Reference

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 8 Codex desktop scheduled tasks L970+ audited: 4 app-local automations `codex-fleet-lane-a`..`d`, 0 repository-checked-in schedule files, 0 broken path pointers; companion Surface 4 GitHub Actions schedules L732+ verified **98/98** registered across `193` `.github/workflows/` files at `b3de690f3d89`, including [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` at L843; `.github/workflows/pm-scheduled.yml` is reusable `workflow_call`-only).
- **Scheduled drift and docs verification workflows:** [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC).

# ID Docs Drift Audit — Slice 28: Research Part 8 (Playbook, Provenance, Purity, Reflection Memo, Scale Hosting)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T05:20:18Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`b95b55063df0`, 2026-12-28 UTC):** Re-audited statically against `b95b55063df04365f8bce6e63951b0858601cec1` (`compiled_by_producer: false`). All cited playbook, purity, and Phase 4 reflection-memo paths (`RS8-01`, `RS8-03`, `RS8-04`) still hold; `participants: 256` in `WorldLimits::default` (`RS8-05`) holds at `pkgs/id/crates/id-worlds/src/world/mod.rs:259,261`. `RS8-02` remains an unverifiable research proposal.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-playbook.md`, `pkgs/id/book/research/research-provenance.md`, `pkgs/id/book/research/research-purity.md`, `pkgs/id/book/research/research-reflection-memo.md`, `pkgs/id/book/research/research-scale-hosting.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                           | Claim summary                                                                                                                                                          | Code `file:line` (symbol)                                                                                                                                  | Verdict          | Disposition / Notes                                                           |
| -------- | --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ----------------------------------------------------------------------------- |
| `RS8-01` | `pkgs/id/book/research/research-playbook.md:92-96`        | Cites `apps/tic-tac-toe/README.md`, `examples/territory/main.roc`, `examples/roc-grid/main.roc`, `examples/roc-world/RocGrid.roc`, and `crates/id-hw-shell/src/lib.rs` | `pkgs/id/{apps/tic-tac-toe/README.md,examples/territory/main.roc,examples/roc-grid/main.roc,examples/roc-world/RocGrid.roc,crates/id-hw-shell/src/lib.rs}` | **holds**        | Exact match: all five cited files exist at their documented paths.            |
| `RS8-02` | `pkgs/id/book/research/research-provenance.md:5,21`       | Proposes provenance reference selectors and Cambria-style read projections                                                                                             | `N/A (research proposal)`                                                                                                                                  | **unverifiable** | Forward-looking research proposal; no current code constant asserted.         |
| `RS8-03` | `pkgs/id/book/research/research-purity.md:182-184`        | Cites `crates/id-caps/src/world_caps/purity.rs`, `examples/roc-world/platform.roc`, and `crates/id-caps/src/library_manifest.rs`                                       | `pkgs/id/crates/id-caps/src/world_caps/purity.rs; `examples/roc-world/platform.roc`; `crates/id-caps/src/library_manifest.rs``                             | **holds**        | Exact match: all three cited files exist.                                     |
| `RS8-04` | `pkgs/id/book/research/research-reflection-memo.md:19-23` | Phase 4 landed `cap_expr.rs`, `specialization.rs`, `world_caps/purity.rs`, `conformance_kit.rs`, and `id-core/src/graph/blob_object.rs`                                | `pkgs/id/crates/id-caps/src/{cap_expr,specialization,world_caps/purity,conformance_kit}.rs; `pkgs/id/crates/id-core/src/graph/blob_object.rs``             | **holds**        | Exact match: all five Phase 4 library contract files exist in the repository. |
| `RS8-05` | `pkgs/id/book/research/research-scale-hosting.md:18`      | Default maximum active participant capabilities is `256`                                                                                                               | `pkgs/id/crates/id-worlds/src/world/mod.rs:261 (`participants: 256`)`                                                                                      | **holds**        | Exact match: `WorldLimits::default().participants == 256`.                    |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-caps/src/conformance_kit.rs && test -f pkgs/id/crates/id-core/src/graph/blob_object.rs && echo OK
grep -n 'participants: 256' pkgs/id/crates/id-worlds/src/world/mod.rs
```

## Notes

- All Phase 4 reflection-memo paths, purity references, and playbook paths hold cleanly.

## Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (verified at `08636e07f4e2`; Surface 4 covers all 95 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`): scheduled at `41 8 * * *` (UTC) with `workflow_dispatch`.

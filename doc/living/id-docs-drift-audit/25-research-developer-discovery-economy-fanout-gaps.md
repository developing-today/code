# ID Docs Drift Audit — Slice 25: Research Part 5 (Developer, Discovery, Economy, Fanout, Gaps)

- **Snapshot commit**: `b0d0a6e4e58ab03e6ba151d0f337c8207fb5d276` (prior snapshot `f2e658cac83d969dd73ffe9743e4b0b803616fa2`)
- **Generated (UTC)**: `2027-01-01T13:19:00Z` (prior `2027-01-01T01:40:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`b0d0a6e4e58a`, 2027-01-01 UTC):** Re-audited statically against `b0d0a6e4e58ab03e6ba151d0f337c8207fb5d276` (`compiled_by_producer: false`). All four developer-workflow pointers (`RS5-01`) and `research-transports.md` (`RS5-04`) still hold; `pub deprecated: bool` on `CapabilityEntry` (`RS5-05`) holds at `pkgs/id/crates/id-caps/src/declaration.rs:226`. `RS5-02` and `RS5-03` remain unverifiable research proposals. Reconciled shifted doc line anchors (`research-developer.md:95-97,99` and `research-gaps.md:15,111`) and cleaned up nested-backtick code spans in `RS5-01` and `RS5-05`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-developer.md`, `pkgs/id/book/research/research-discovery-search.md`, `pkgs/id/book/research/research-economy.md`, `pkgs/id/book/research/research-fanout-records.md`, `pkgs/id/book/research/research-gaps.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `0` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                        | Claim summary                                                                                                                      | Code `file:line` (symbol)                                                                                                                                              | Verdict          | Disposition / Notes                                                               |
| -------- | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------- |
| `RS5-01` | `pkgs/id/book/research/research-developer.md:95-97,99` | Cites `id-cli/src/cli/world.rs`, `examples/roc-counter/main.roc`, `examples/roc-world/README.md`, and `id-worlds/src/world_dev.rs` | `pkgs/id/crates/id-cli/src/cli/world.rs`, `pkgs/id/examples/roc-counter/main.roc`, `pkgs/id/examples/roc-world/README.md`, `pkgs/id/crates/id-worlds/src/world_dev.rs` | **holds**        | Exact match: all four cited developer-workflow files exist.                       |
| `RS5-02` | `pkgs/id/book/research/research-discovery-search.md:5` | Research proposal for graph query/search fusion pinned to historical revision `7310a95730`                                         | `N/A (research proposal)`                                                                                                                                              | **unverifiable** | Forward-looking research proposal with no current-HEAD runtime constant asserted. |
| `RS5-03` | `pkgs/id/book/research/research-economy.md:5,9`        | Research proposal for token/receipt/payer contracts pinned to historical revision `7310a95730`                                     | `N/A (research proposal)`                                                                                                                                              | **unverifiable** | Forward-looking research proposal; no current-HEAD code drift asserted.           |
| `RS5-04` | `pkgs/id/book/research/research-fanout-records.md:17`  | Index of Track E (`research-transports.md`) and sibling research fan-out chapters                                                  | `pkgs/id/book/research/research-transports.md:1`                                                                                                                       | **holds**        | Linked sibling research chapter exists in `pkgs/id/book/research/`.               |
| `RS5-05` | `pkgs/id/book/research/research-gaps.md:15,111`        | Capability declarations in `crates/id-caps/src/declaration.rs` carry `deprecated: bool`                                            | `pkgs/id/crates/id-caps/src/declaration.rs:226` (`pub deprecated: bool`)                                                                                               | **holds**        | Exact match: `pub deprecated: bool` is defined on `CapabilityEntry`.              |

## Re-runnable Verification Method

```bash
grep -n 'pub deprecated: bool' pkgs/id/crates/id-caps/src/declaration.rs
test -f pkgs/id/crates/id-worlds/src/world_dev.rs && test -f pkgs/id/examples/roc-counter/main.roc && echo OK
```

## Notes

- Developer workflow pointers and `deprecated: bool` in `id-caps/src/declaration.rs:226` hold cleanly; discovery and economy chapters are forward-looking research proposals.

## Related Living Specifications

- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) — Surface 4 GitHub Actions schedules re-verified at `b0d0a6e4e58a`: `98/98` scheduled workflows registered across `193` workflows with `0` unregistered; `.github/workflows/pm-scheduled.yml` is a `workflow_call`-only reusable runner, and [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) is now registered (`compiled_by_producer: false`).
- [`patch-series-exchange.md`](../patch-series-exchange.md) — Flat `r3` producer exchange contract.

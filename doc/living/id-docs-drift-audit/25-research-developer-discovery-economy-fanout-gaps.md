# ID Docs Drift Audit — Slice 25: Research Part 5 (Developer, Discovery, Economy, Fanout, Gaps)

- **Snapshot commit**: `ea24b05fad95e692669a22507f349934cbcc8c7c` (prior snapshot `37942e92da6e59f5c97718506af173dcdd4568a2`)
- **Generated (UTC)**: `2027-01-02T16:42:00Z` (prior `2027-01-02T11:18:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`ea24b05fad95`, 2027-01-02T16:42:00Z):** Re-audited statically against `ea24b05fad95e692669a22507f349934cbcc8c7c` (`compiled_by_producer: false`). All four developer-workflow pointers (`RS5-01`) and `research-transports.md` (`RS5-04`) still hold; `pub deprecated: bool` on `CapabilityEntry` (`RS5-05`) holds at `pkgs/id/crates/id-caps/src/declaration.rs:226`. `RS5-02` and `RS5-03` remain unverifiable research proposals. Live tallies remain **3 holds | 0 drifted | 2 unverifiable**. Reconciled Surface 4 parity (`doc/fleet-schedule-registry.md`, `1071` lines, heading at `L792`): `105/106` top-level `on.schedule` workflows registered across `202` workflows (`.github/workflows/tofu-cloudflare.yml` unregistered), `.github/workflows/pm-scheduled.yml` triggers (`workflow_call` at `L24`, `workflow_dispatch` at `L41`), and `id-mark-assets.yml` registry anchor (`L911`, previously `L874`).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-developer.md`, `pkgs/id/book/research/research-discovery-search.md`, `pkgs/id/book/research/research-economy.md`, `pkgs/id/book/research/research-fanout-records.md`, `pkgs/id/book/research/research-gaps.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `0` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                          | Claim summary                                                                                                                      | Code `file:line` (symbol)                                                                                                                                              | Verdict          | Disposition / Notes                                                               |
| -------- | -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------- |
| `RS5-01` | `pkgs/id/book/research/research-developer.md:98-100,102` | Cites `id-cli/src/cli/world.rs`, `examples/roc-counter/main.roc`, `examples/roc-world/README.md`, and `id-worlds/src/world_dev.rs` | `pkgs/id/crates/id-cli/src/cli/world.rs`, `pkgs/id/examples/roc-counter/main.roc`, `pkgs/id/examples/roc-world/README.md`, `pkgs/id/crates/id-worlds/src/world_dev.rs` | **holds**        | Exact match: all four cited developer-workflow files exist.                       |
| `RS5-02` | `pkgs/id/book/research/research-discovery-search.md:5`   | Research proposal for graph query/search fusion pinned to historical revision `7310a95730`                                         | `N/A (research proposal)`                                                                                                                                              | **unverifiable** | Forward-looking research proposal with no current-HEAD runtime constant asserted. |
| `RS5-03` | `pkgs/id/book/research/research-economy.md:5,9`          | Research proposal for token/receipt/payer contracts pinned to historical revision `7310a95730`                                     | `N/A (research proposal)`                                                                                                                                              | **unverifiable** | Forward-looking research proposal; no current-HEAD code drift asserted.           |
| `RS5-04` | `pkgs/id/book/research/research-fanout-records.md:17`    | Index of Track E (`research-transports.md`) and sibling research fan-out chapters                                                  | `pkgs/id/book/research/research-transports.md:1`                                                                                                                       | **holds**        | Linked sibling research chapter exists in `pkgs/id/book/research/`.               |
| `RS5-05` | `pkgs/id/book/research/research-gaps.md:15,111`          | Capability declarations in `crates/id-caps/src/declaration.rs` carry `deprecated: bool`                                            | `pkgs/id/crates/id-caps/src/declaration.rs:226` (`pub deprecated: bool`)                                                                                               | **holds**        | Exact match: `pub deprecated: bool` is defined on `CapabilityEntry`.              |

## Re-runnable Verification Method

```bash
grep -n 'pub deprecated: bool' pkgs/id/crates/id-caps/src/declaration.rs
test -f pkgs/id/crates/id-worlds/src/world_dev.rs && test -f pkgs/id/examples/roc-counter/main.roc && echo OK
```

## Notes

- Developer workflow pointers and `deprecated: bool` in `id-caps/src/declaration.rs:226` hold cleanly; discovery and economy chapters are forward-looking research proposals.

## Related Living Specifications

- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) — Surface 4 GitHub Actions schedules (`L792`, `1071` lines) re-verified at `ea24b05fad95`: `105/106` top-level `on.schedule` workflows registered across `202` `.github/workflows/*.yml` files (`.github/workflows/tofu-cloudflare.yml` unregistered; [`.github/workflows/pm-scheduled.yml`](../../../.github/workflows/pm-scheduled.yml) declares `workflow_call` at line `24` and `workflow_dispatch` at line `41`; [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) registered at line `911`, previously `874`; `compiled_by_producer: false`).
- [`patch-series-exchange.md`](../patch-series-exchange.md) — Flat `r3` producer exchange contract.

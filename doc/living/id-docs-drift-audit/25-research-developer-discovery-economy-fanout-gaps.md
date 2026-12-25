# ID Docs Drift Audit — Slice 25: Research Part 5 (Developer, Discovery, Economy, Fanout, Gaps)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T04:50:29Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-developer.md`, `pkgs/id/book/research/research-discovery-search.md`, `pkgs/id/book/research/research-economy.md`, `pkgs/id/book/research/research-fanout-records.md`, `pkgs/id/book/research/research-gaps.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `0` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                        | Claim summary                                                                                                                      | Code `file:line` (symbol)                                                                                                               | Verdict          | Disposition / Notes                                                               |
| -------- | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------- |
| `RS5-01` | `pkgs/id/book/research/research-developer.md:83-87`    | Cites `id-cli/src/cli/world.rs`, `examples/roc-counter/main.roc`, `examples/roc-world/README.md`, and `id-worlds/src/world_dev.rs` | `pkgs/id/crates/id-cli/src/cli/world.rs; `examples/roc-counter/main.roc`; `examples/roc-world/README.md`; `id-worlds/src/world_dev.rs`` | **holds**        | Exact match: all four cited developer-workflow files exist.                       |
| `RS5-02` | `pkgs/id/book/research/research-discovery-search.md:5` | Research proposal for graph query/search fusion pinned to historical revision `7310a95730`                                         | `N/A (research proposal)`                                                                                                               | **unverifiable** | Forward-looking research proposal with no current-HEAD runtime constant asserted. |
| `RS5-03` | `pkgs/id/book/research/research-economy.md:5,9`        | Research proposal for token/receipt/payer contracts pinned to historical revision `7310a95730`                                     | `N/A (research proposal)`                                                                                                               | **unverifiable** | Forward-looking research proposal; no current-HEAD code drift asserted.           |
| `RS5-04` | `pkgs/id/book/research/research-fanout-records.md:17`  | Index of Track E (`research-transports.md`) and sibling research fan-out chapters                                                  | `pkgs/id/book/research/research-transports.md:1`                                                                                        | **holds**        | Linked sibling research chapter exists in `pkgs/id/book/research/`.               |
| `RS5-05` | `pkgs/id/book/research/research-gaps.md:15,103`        | Capability declarations in `crates/id-caps/src/declaration.rs` carry `deprecated: bool`                                            | `pkgs/id/crates/id-caps/src/declaration.rs:227 (`pub deprecated: bool`)`                                                                | **holds**        | Exact match: `pub deprecated: bool` is defined on `CapabilityEntry`.              |

## Re-runnable Verification Method

```bash
grep -n 'pub deprecated: bool' pkgs/id/crates/id-caps/src/declaration.rs
test -f pkgs/id/crates/id-worlds/src/world_dev.rs && test -f pkgs/id/examples/roc-counter/main.roc && echo OK
```

## Notes

- Developer workflow pointers and `deprecated: bool` in `id-caps/src/declaration.rs:227` hold cleanly; discovery and economy chapters are forward-looking research proposals.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS5-01` | `pkgs/id/book/research/research-developer.md:83-87` | Cites `id-cli/src/cli/world.rs`, `examples/roc-counter/main.roc`, `examples/roc-world/README.md`, and `id-worlds/src/world_dev.rs` | `pkgs/id/crates/id-cli/src/cli/world.rs; `examples/roc-counter/main.roc`; `examples/roc-world/README.md`; `id-worlds/src/world_dev.rs`` | **holds** | Exact match: all four cited developer-workflow files exist. |
  | `RS5-02` | `pkgs/id/book/research/research-discovery-search.md:5` | Research proposal for graph query/search fusion pinned to historical revision `7310a95730` | `N/A (research proposal)` | **unverifiable** | Forward-looking research proposal with no current-HEAD runtime constant asserted. |
  | `RS5-03` | `pkgs/id/book/research/research-economy.md:5,9` | Research proposal for token/receipt/payer contracts pinned to historical revision `7310a95730` | `N/A (research proposal)` | **unverifiable** | Forward-looking research proposal; no current-HEAD code drift asserted. |
  | `RS5-04` | `pkgs/id/book/research/research-fanout-records.md:17` | Index of Track E (`research-transports.md`) and sibling research fan-out chapters | `pkgs/id/book/research/research-transports.md:1` | **holds** | Linked sibling research chapter exists in `pkgs/id/book/research/`. |
  | `RS5-05` | `pkgs/id/book/research/research-gaps.md:15,103` | Capability declarations in `crates/id-caps/src/declaration.rs` carry `deprecated: bool` | `pkgs/id/crates/id-caps/src/declaration.rs:227 (`pub deprecated: bool`)` | **holds** | Exact match: `pub deprecated: bool` is defined on `CapabilityEntry`. |

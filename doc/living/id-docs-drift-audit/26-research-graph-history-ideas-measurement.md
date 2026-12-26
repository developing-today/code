# ID Docs Drift Audit — Slice 26: Research Part 6 (Graph Access, Graph, History, Idea Inventory, Measurement)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T05:20:18Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-graph-access.md`, `pkgs/id/book/research/research-graph.md`, `pkgs/id/book/research/research-history.md`, `pkgs/id/book/research/research-idea-inventory.md`, `pkgs/id/book/research/research-measurement.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `0` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                       | Claim summary                                                                                                      | Code `file:line` (symbol)                                                                                                 | Verdict          | Disposition / Notes                                                               |
| -------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------- |
| `RS6-01` | `pkgs/id/book/research/research-graph-access.md:3`    | Track C research fan-out chapter written 2026-12-03 against `f85a41c42d`                                           | `N/A (research analysis)`                                                                                                 | **unverifiable** | Dated architectural research chapter; no drifted live code constant asserted.     |
| `RS6-02` | `pkgs/id/book/research/research-graph.md:13-15`       | Summarises namespace registry generation checks, partial replication manifests, and local deletion states          | `pkgs/id/crates/id-core/src/namespace_definition.rs:1`                                                                    | **holds**        | Namespace definition and graph core modules exist as described.                   |
| `RS6-03` | `pkgs/id/book/research/research-history.md:3,80`      | Track A historical systems literature survey (Jini leasing, etc.)                                                  | `N/A (literature survey)`                                                                                                 | **unverifiable** | External systems literature survey; no repository code constant asserted.         |
| `RS6-04` | `pkgs/id/book/research/research-idea-inventory.md:14` | References sibling chapter `pkgs/id/book/research/research-transports.md` and IDEA-0458..0467 catalogue            | `pkgs/id/book/research/research-transports.md:1`                                                                          | **holds**        | Sibling research chapter exists at the documented path.                           |
| `RS6-05` | `pkgs/id/book/research/research-measurement.md:15,41` | Default maximum active participant capabilities is `256`, and the shared record-port fixture contains `25` vectors | `pkgs/id/crates/id-worlds/src/world/mod.rs:238 (`participants: 256`); `pkgs/id/tests/fixtures/port-v1.json` (25 vectors)` | **holds**        | Exact match on both `participants: 256` and the 25-vector `port-v1.json` fixture. |

## Re-runnable Verification Method

```bash
grep -n 'participants: 256' pkgs/id/crates/id-worlds/src/world/mod.rs
python3 -c 'import json; print(len(json.load(open("pkgs/id/tests/fixtures/port-v1.json"))["vectors"]))'
```

## Notes

- Both checkable numerical invariants (`participants: 256` and `25` vectors in `port-v1.json`) hold cleanly.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS6-01` | `pkgs/id/book/research/research-graph-access.md:3` | Track C research fan-out chapter written 2026-12-03 against `f85a41c42d` | `N/A (research analysis)` | **unverifiable** | Dated architectural research chapter; no drifted live code constant asserted. |
  | `RS6-02` | `pkgs/id/book/research/research-graph.md:13-15` | Summarises namespace registry generation checks, partial replication manifests, and local deletion states | `pkgs/id/crates/id-core/src/namespace_definition.rs:1` | **holds** | Namespace definition and graph core modules exist as described. |
  | `RS6-03` | `pkgs/id/book/research/research-history.md:3,80` | Track A historical systems literature survey (Jini leasing, etc.) | `N/A (literature survey)` | **unverifiable** | External systems literature survey; no repository code constant asserted. |
  | `RS6-04` | `pkgs/id/book/research/research-idea-inventory.md:14` | References sibling chapter `pkgs/id/book/research/research-transports.md` and IDEA-0458..0467 catalogue | `pkgs/id/book/research/research-transports.md:1` | **holds** | Sibling research chapter exists at the documented path. |
  | `RS6-05` | `pkgs/id/book/research/research-measurement.md:15,41` | Default maximum active participant capabilities is `256`, and the shared record-port fixture contains `25` vectors | `pkgs/id/crates/id-worlds/src/world/mod.rs:238 (`participants: 256`); `pkgs/id/tests/fixtures/port-v1.json` (25 vectors)` | **holds** | Exact match on both `participants: 256` and the 25-vector `port-v1.json` fixture. |

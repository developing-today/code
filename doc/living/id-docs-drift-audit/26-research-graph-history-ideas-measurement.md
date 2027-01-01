# ID Docs Drift Audit — Slice 26: Research Part 6 (Graph Access, Graph, History, Idea Inventory, Measurement)

- **Snapshot commit**: `f2e658cac83d969dd73ffe9743e4b0b803616fa2` (prior snapshot `b95b55063df04365f8bce6e63951b0858601cec1`)
- **Generated (UTC)**: `2027-01-01T01:40:00Z` (prior `2026-12-28T00:00:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`af50dfeb5a`, 2027-01-01 UTC):** Re-audited statically against `af50dfeb5ac72b1228ab87a87bcb3e3cb9c6a1ec` (`compiled_by_producer: false`). `RS6-02` (`pkgs/id/crates/id-core/src/namespace_definition.rs:1`), `RS6-04` (`pkgs/id/book/research/research-idea-inventory.md:16` referencing `pkgs/id/book/research/research-transports.md`), and `RS6-05` (`participants: 256` in `WorldLimits::default` at `pkgs/id/crates/id-worlds/src/world/mod.rs:258,261` and `25` vectors in `pkgs/id/tests/fixtures/port-v1.json`) all hold. `RS6-01` and `RS6-03` remain unverifiable. All 6/6 relative links resolve. Live tallies remain **3 holds | 0 drifted | 2 unverifiable**.

> **Status update (`f2e658cac8`, 2027-01-01 UTC):** Re-audited statically against `f2e658cac83d969dd73ffe9743e4b0b803616fa2` (`compiled_by_producer: false`). `namespace_definition.rs` (`RS6-02`), `research-transports.md` (`RS6-04`), and the 25-vector `pkgs/id/tests/fixtures/port-v1.json` fixture plus `participants: 256` in `WorldLimits::default` (`RS6-05`, `pkgs/id/crates/id-worlds/src/world/mod.rs:258,261`) still hold. `RS6-01` and `RS6-03` remain unverifiable. Reconciled shifted doc/code line anchors (`research-idea-inventory.md:16`, `research-measurement.md:15,62`, `world/mod.rs:258,261`) and cleaned up nested-backtick code spans in `RS6-05`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-graph-access.md`, `pkgs/id/book/research/research-graph.md`, `pkgs/id/book/research/research-history.md`, `pkgs/id/book/research/research-idea-inventory.md`, `pkgs/id/book/research/research-measurement.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `0` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                       | Claim summary                                                                                                      | Code `file:line` (symbol)                                                                                                     | Verdict          | Disposition / Notes                                                               |
| -------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------- |
| `RS6-01` | `pkgs/id/book/research/research-graph-access.md:3`    | Track C research fan-out chapter written 2026-12-03 against `f85a41c42d`                                           | `N/A (research analysis)`                                                                                                     | **unverifiable** | Dated architectural research chapter; no drifted live code constant asserted.     |
| `RS6-02` | `pkgs/id/book/research/research-graph.md:13-15`       | Summarises namespace registry generation checks, partial replication manifests, and local deletion states          | `pkgs/id/crates/id-core/src/namespace_definition.rs:1`                                                                        | **holds**        | Namespace definition and graph core modules exist as described.                   |
| `RS6-03` | `pkgs/id/book/research/research-history.md:3,80`      | Track A historical systems literature survey (Jini leasing, etc.)                                                  | `N/A (literature survey)`                                                                                                     | **unverifiable** | External systems literature survey; no repository code constant asserted.         |
| `RS6-04` | `pkgs/id/book/research/research-idea-inventory.md:16` | References sibling chapter `pkgs/id/book/research/research-transports.md` and IDEA-0458..0467 catalogue            | `pkgs/id/book/research/research-transports.md:1`                                                                              | **holds**        | Sibling research chapter exists at the documented path.                           |
| `RS6-05` | `pkgs/id/book/research/research-measurement.md:15,62` | Default maximum active participant capabilities is `256`, and the shared record-port fixture contains `25` vectors | `pkgs/id/crates/id-worlds/src/world/mod.rs:258,261` (`participants: 256`), `pkgs/id/tests/fixtures/port-v1.json` (25 vectors) | **holds**        | Exact match on both `participants: 256` and the 25-vector `port-v1.json` fixture. |

## Re-runnable Verification Method

```bash
grep -n 'participants: 256' pkgs/id/crates/id-worlds/src/world/mod.rs
python3 -c 'import json; print(len(json.load(open("pkgs/id/tests/fixtures/port-v1.json"))["vectors"]))'
```

## Notes

- Both checkable numerical invariants (`participants: 256` and `25` vectors in `port-v1.json`) hold cleanly.

## Living Roc Host ABI Cross-Reference

World-runtime participant invariants and research claims audited here remain anchored to the living Roc host ABI contracts audited at `2bb4e15ef853`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).

## Fleet Schedule & CI Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 1 Muse cron L298–L451, 149 table rows at `f9e2058ea9a6`; header retains 2026-11-03 baseline pending next full live recount; Surface 4 GitHub Actions schedules L732–L844 verified 98/98 across 193 `.github/workflows/*.yml` files).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).

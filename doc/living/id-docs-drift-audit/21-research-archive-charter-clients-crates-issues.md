# ID Docs Drift Audit — Slice 21: Research Part 1 (Archive, Charter, Clients, Crates, Issue Map)

- **Snapshot commit**: `bab1fd6e3c477283bd908b459daf4fe1571d364b`
- **Generated (UTC)**: `2026-12-28T17:13:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`af50dfeb5a`, 2027-01-01 UTC):** Re-audited statically against `af50dfeb5ac72b1228ab87a87bcb3e3cb9c6a1ec` (`compiled_by_producer: false`). `RS1-03` (`pkgs/id/book/research/clients.md:18` table row rev `15` vs. `clients.md:22,140` and live `pkgs/id/contract/shell-contract.v1.json:3-4` `"version": 1, "revision": 30`, `56` client / `47` server / `4` transports) and `RS1-05` (`pkgs/id/book/research/crates.md:7` still cites `17` packages vs. live `pkgs/id/Cargo.toml:23-62,69-95` `39` packages / `38` `workspace.members` / `33` crates under `crates/` / `25` `default-members`) remain open. All 6/6 relative links resolve. Live tallies remain **2 holds | 2 drifted | 2 unverifiable**.

> **Status update (`0b24b47ded`, 2027-01-01 UTC):** Re-audited statically against `0b24b47dedd54335b21bc82918107e8fa077b1e2` (`compiled_by_producer: false`). `RS1-03` (`pkgs/id/book/research/clients.md:18` table row rev `15` with L22 rev `30` live delta vs. live `pkgs/id/contract/shell-contract.v1.json` `"version": 1, "revision": 30`, `56` client / `47` server / `4` transports) and `RS1-05` (`pkgs/id/book/research/crates.md:7` still cites `17` packages vs. live `pkgs/id/Cargo.toml:23-62,69-95` `39` packages / `38` `workspace.members` / `33` crates under `crates/` / `25` `default-members`) remain unchanged. Live tallies remain **2 holds | 2 drifted | 2 unverifiable**.

> **Status update (`bab1fd6e3c`, 2026-12-28 UTC):** Re-audited statically against `bab1fd6e3c477283bd908b459daf4fe1571d364b` (`compiled_by_producer: false`). `RS1-03` (`pkgs/id/book/research/clients.md:18`, historical Nov 23 snapshot pin) still lists revision `15` in the snapshot table while `clients.md:22` now carries a `b056235b` status update noting live `pkgs/id/contract/shell-contract.v1.json:4` is `"revision": 30` (`56` client frames, `47` server frames, `4` transports). `RS1-05` (`pkgs/id/book/research/crates.md:7`) remains **drifted**: it still cites `17` packages (`root` + `16` crates) while `pkgs/id/Cargo.toml:23-62` defines **39** packages total (root `id` + **38** `workspace.members`: **33** crates under `pkgs/id/crates/`, `firmware`, and **4** `examples/flock-*` crates; **25** `default-members` at `Cargo.toml:69-95`). `RS1-02` (2/2 files) and `RS1-04` (4/4 files) still hold; `RS1-01` and `RS1-06` remain unverifiable.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/archive-review.md`, `pkgs/id/book/research/charter.md`, `pkgs/id/book/research/clients.md`, `pkgs/id/book/research/crates.md`, `pkgs/id/book/research/current-issue-map.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `2` holds | `2` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                 | Claim summary                                                                                                                                     | Code `file:line` (symbol)                                                                                                  | Verdict          | Disposition / Notes                                                                                                                                                        |
| -------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `RS1-01` | `pkgs/id/book/research/archive-review.md:42-47` | Archive review indexes historical design records pinned at commit `4cfceaa8afc`                                                                   | `doc/ (historical archive index)`                                                                                          | **unverifiable** | Historical archive summary pinned to an earlier snapshot; no live runtime constant asserted.                                                                               |
| `RS1-02` | `pkgs/id/book/research/charter.md:36,40`        | Root package composes CLI/library entry points; shared core holds graph types; provider registry and MCP policy session are separate entry points | `pkgs/id/src/lib.rs:261`; `pkgs/id/crates/id-caps/src/mcp_policy.rs:1`                                                     | **holds**        | Architectural boundaries match the shipped workspace crate layout.                                                                                                         |
| `RS1-03` | `pkgs/id/book/research/clients.md:18,22`        | Historical Nov 23 table row cites Shell contract Version 1 revision 15 (annotated by L22 status update to rev 30)                                 | `pkgs/id/contract/shell-contract.v1.json:3-4` (`"version": 1`, `"revision": 30`; `56` client, `47` server, `4` transports) | **drifted**      | Snapshot table row at L18 still cites revision `15` (drifted by `15` revisions from live `"revision": 30`), though L22 now records the rev `30` live delta.                |
| `RS1-04` | `pkgs/id/book/research/clients.md:109-113`      | References `pkgs/id/apps/tic-tac-toe/README.md`, `examples/territory/main.roc`, `crates/id-native-shell/src/main.rs`, and `scene.rs`              | `pkgs/id/apps/tic-tac-toe/README.md`; `examples/territory/main.roc`; `id-native-shell/src/{main,scene}.rs`                 | **holds**        | Exact match: all four cited files exist at their documented paths.                                                                                                         |
| `RS1-05` | `pkgs/id/book/research/crates.md:7`             | Workspace consists of the root package and 16 member manifests under `pkgs/id/crates/` (17 packages total)                                        | `pkgs/id/Cargo.toml:23-62,69-95` (`[workspace] members`, `default-members`)                                                | **drifted**      | fix doc: workspace now has `39` packages total (root `id` + `38` members: `33` under `crates/`, `firmware`, `4` `examples/flock-*`; `25` `default-members`), up from `17`. |
| `RS1-06` | `pkgs/id/book/research/current-issue-map.md:7`  | Strict 3-label ID union (`app/id`, `epic/id-program`, `epic/id-platform`) holds 102 open issues (dated point-in-time census)                      | `GitHub issue tracker (live census)`                                                                                       | **unverifiable** | Point-in-time GitHub issue count; static code audit cannot verify live open-issue totals.                                                                                  |

## Re-runnable Verification Method

```bash
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
grep -n 'members' pkgs/id/Cargo.toml
test -f pkgs/id/crates/id-native-shell/src/scene.rs && echo OK
```

## Notes

- `research/crates.md:7` still lists `17` packages (root + `16` crates); at `bab1fd6e3c`, `pkgs/id/Cargo.toml` defines `39` packages total (root `id` + `38` members: `33` crates under `crates/`, `firmware`, and `4` `examples/flock-*` crates; `25` `default-members`).
- `research/clients.md:18` preserves the Nov 23 snapshot pin (`revision 15`), while `clients.md:22` documents the live `shell-contract.v1.json` revision `30` (`56` client frames, `47` server frames, `4` transports).

## Related Living Specifications

- [`clients.md`](../../../pkgs/id/book/research/clients.md) and [`research/crates.md`](../../../pkgs/id/book/research/crates.md)
- [`shell-contract.v1.json`](../../../pkgs/id/contract/shell-contract.v1.json)
- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md)

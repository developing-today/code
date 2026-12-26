# ID Docs Drift Audit — Slice 21: Research Part 1 (Archive, Charter, Clients, Crates, Issue Map)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T04:50:29Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/archive-review.md`, `pkgs/id/book/research/charter.md`, `pkgs/id/book/research/clients.md`, `pkgs/id/book/research/crates.md`, `pkgs/id/book/research/current-issue-map.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `2` holds | `2` drifted | `2` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                 | Claim summary                                                                                                                                     | Code `file:line` (symbol)                                                                                  | Verdict          | Disposition / Notes                                                                                                       |
| -------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `RS1-01` | `pkgs/id/book/research/archive-review.md:42-47` | Archive review indexes historical design records pinned at commit `4cfceaa8afc`                                                                   | `doc/ (historical archive index)`                                                                          | **unverifiable** | Historical archive summary pinned to an earlier snapshot; no live runtime constant asserted.                              |
| `RS1-02` | `pkgs/id/book/research/charter.md:32,40`        | Root package composes CLI/library entry points; shared core holds graph types; provider registry and MCP policy session are separate entry points | `pkgs/id/src/lib.rs:209; `pkgs/id/crates/id-caps/src/mcp_policy.rs:1``                                     | **holds**        | Architectural boundaries match the shipped workspace crate layout.                                                        |
| `RS1-03` | `pkgs/id/book/research/clients.md:18`           | Shell contract is Version 1 revision 15                                                                                                           | `pkgs/id/contract/shell-contract.v1.json:2-4 (`"revision": 25`)`                                           | **drifted**      | fix doc: shell contract has advanced to revision 25 (drifted by 10 revisions).                                            |
| `RS1-04` | `pkgs/id/book/research/clients.md:107-111`      | References `pkgs/id/apps/tic-tac-toe/README.md`, `examples/territory/main.roc`, `crates/id-native-shell/src/main.rs`, and `scene.rs`              | `pkgs/id/apps/tic-tac-toe/README.md; `examples/territory/main.roc`; `id-native-shell/src/{main,scene}.rs`` | **holds**        | Exact match: all four cited files exist at their documented paths.                                                        |
| `RS1-05` | `pkgs/id/book/research/crates.md:7`             | Workspace consists of the root package and 16 member manifests under `pkgs/id/crates/` (17 packages total)                                        | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)`                                                         | **drifted**      | fix doc: workspace now has 31 packages (root `id` + 29 crates under `crates/` + `firmware`), nearly double the 17 listed. |
| `RS1-06` | `pkgs/id/book/research/current-issue-map.md:7`  | Strict 3-label ID union (`app/id`, `epic/id-program`, `epic/id-platform`) holds 102 open issues (dated point-in-time census)                      | `GitHub issue tracker (live census)`                                                                       | **unverifiable** | Point-in-time GitHub issue count; static code audit cannot verify live open-issue totals.                                 |

## Re-runnable Verification Method

```bash
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
grep -n 'members' pkgs/id/Cargo.toml
test -f pkgs/id/crates/id-native-shell/src/scene.rs && echo OK
```

## Notes

- `research/crates.md:7` still lists 17 packages (root + 16 crates); the workspace now has 31 packages.
- `research/clients.md:18` still cites shell contract revision 15 (now revision 25).
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS1-01` | `pkgs/id/book/research/archive-review.md:42-47` | Archive review indexes historical design records pinned at commit `4cfceaa8afc` | `doc/ (historical archive index)` | **unverifiable** | Historical archive summary pinned to an earlier snapshot; no live runtime constant asserted. |
  | `RS1-02` | `pkgs/id/book/research/charter.md:32,40` | Root package composes CLI/library entry points; shared core holds graph types; provider registry and MCP policy session are separate entry points | `pkgs/id/src/lib.rs:209; `pkgs/id/crates/id-caps/src/mcp_policy.rs:1`` | **holds** | Architectural boundaries match the shipped workspace crate layout. |
| `RS1-03` | `pkgs/id/book/research/clients.md:18` | Shell contract is Version 1 revision 15 | `pkgs/id/contract/shell-contract.v1.json:2-4 (`"revision": 25`)` | **drifted** | fix doc: shell contract has advanced to revision 25 (drifted by 10 revisions). |
| `RS1-04` | `pkgs/id/book/research/clients.md:107-111` | References `pkgs/id/apps/tic-tac-toe/README.md`, `examples/territory/main.roc`, `crates/id-native-shell/src/main.rs`, and `scene.rs` | `pkgs/id/apps/tic-tac-toe/README.md; `examples/territory/main.roc`; `id-native-shell/src/{main,scene}.rs`` | **holds** | Exact match: all four cited files exist at their documented paths. |
  | `RS1-05` | `pkgs/id/book/research/crates.md:7` | Workspace consists of the root package and 16 member manifests under `pkgs/id/crates/` (17 packages total) | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)` | **drifted** | fix doc: workspace now has 31 packages (root `id` + 29 crates under `crates/` + `firmware`), nearly double the 17 listed. |
  | `RS1-06` | `pkgs/id/book/research/current-issue-map.md:7` | Strict 3-label ID union (`app/id`, `epic/id-program`, `epic/id-platform`) holds 102 open issues (dated point-in-time census) | `GitHub issue tracker (live census)` | **unverifiable** | Point-in-time GitHub issue count; static code audit cannot verify live open-issue totals. |

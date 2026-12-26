# ID Docs Drift Audit — Slice 24: Research Part 4 (Authority, Catalogue, Clients, Contracts, Data)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T04:50:29Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-authority.md`, `pkgs/id/book/research/research-catalogue.md`, `pkgs/id/book/research/research-clients.md`, `pkgs/id/book/research/research-contracts.md`, `pkgs/id/book/research/research-data.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                              | Code `file:line` (symbol)                                                                                                                                 | Verdict          | Disposition / Notes                                                               |
| -------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------- |
| `RS4-01` | `pkgs/id/book/research/research-authority.md:72-77` | Cites `id-core/src/petname.rs`, `id-directory/src/invites/{invitation,event}.rs`, `id-core/src/graph/{delegation,cross_signing}.rs`, and `id-caps/src/agent_delegation.rs` | `pkgs/id/crates/{id-core,id-directory,id-caps}/src/... (6 files)`                                                                                         | **holds**        | Exact match: all six cited authority/delegation source files exist.               |
| `RS4-02` | `pkgs/id/book/research/research-catalogue.md:24-29` | Cites `id-caps/src/world_caps.rs`, `id-worlds/src/world/actor/execution.rs`, `examples/roc-world/{RocCap,platform}.roc`, and `id-worlds/src/world/actor.rs`                | `pkgs/id/crates/id-caps/src/world_caps.rs; `id-worlds/src/world/actor/execution.rs`; `examples/roc-world/{RocCap,platform}.roc``                          | **holds**        | Exact match: all five cited capability-catalogue files exist.                     |
| `RS4-03` | `pkgs/id/book/research/research-clients.md:80-84`   | Cites `id-native-shell/src/{main,widget}.rs`, `capability-statement.json`, `tests/capability_statement.rs`, and `id-core/src/world_presentation.rs`                        | `pkgs/id/crates/id-native-shell/{src/main.rs,src/widget.rs,capability-statement.json,tests/capability_statement.rs}; `id-core/src/world_presentation.rs`` | **holds**        | Exact match: all five cited native-shell and presentation files exist.            |
| `RS4-04` | `pkgs/id/book/research/research-contracts.md:11`    | Prescriptive contract guidance on peer-class metadata visibility before comparing stores                                                                                   | `N/A (research guidance)`                                                                                                                                 | **unverifiable** | Normative design recommendation rather than a checkable claim about current code. |
| `RS4-05` | `pkgs/id/book/research/research-data.md:12`         | `id-pg` translates and refuses rather than passing raw SQL through (citing `refusal.rs`)                                                                                   | `pkgs/id/crates/id-pg/src/refusal.rs:1`                                                                                                                   | **holds**        | Exact match: `pkgs/id/crates/id-pg/src/refusal.rs` exists in the workspace.       |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-core/src/petname.rs && test -f pkgs/id/crates/id-caps/src/world_caps.rs && echo OK
test -f pkgs/id/crates/id-pg/src/refusal.rs && test -f pkgs/id/crates/id-native-shell/capability-statement.json && echo OK
```

## Notes

- All 17 cited source files across authority, catalogue, clients, and `id-pg` exist at their documented paths.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS4-01` | `pkgs/id/book/research/research-authority.md:72-77` | Cites `id-core/src/petname.rs`, `id-directory/src/invites/{invitation,event}.rs`, `id-core/src/graph/{delegation,cross_signing}.rs`, and `id-caps/src/agent_delegation.rs` | `pkgs/id/crates/{id-core,id-directory,id-caps}/src/... (6 files)` | **holds** | Exact match: all six cited authority/delegation source files exist. |
  | `RS4-02` | `pkgs/id/book/research/research-catalogue.md:24-29` | Cites `id-caps/src/world_caps.rs`, `id-worlds/src/world/actor/execution.rs`, `examples/roc-world/{RocCap,platform}.roc`, and `id-worlds/src/world/actor.rs` | `pkgs/id/crates/id-caps/src/world_caps.rs; `id-worlds/src/world/actor/execution.rs`; `examples/roc-world/{RocCap,platform}.roc`` | **holds** | Exact match: all five cited capability-catalogue files exist. |
| `RS4-03` | `pkgs/id/book/research/research-clients.md:80-84` | Cites `id-native-shell/src/{main,widget}.rs`, `capability-statement.json`, `tests/capability_statement.rs`, and `id-core/src/world_presentation.rs` | `pkgs/id/crates/id-native-shell/{src/main.rs,src/widget.rs,capability-statement.json,tests/capability_statement.rs}; `id-core/src/world_presentation.rs`` | **holds** | Exact match: all five cited native-shell and presentation files exist. |
  | `RS4-04` | `pkgs/id/book/research/research-contracts.md:11` | Prescriptive contract guidance on peer-class metadata visibility before comparing stores | `N/A (research guidance)` | **unverifiable** | Normative design recommendation rather than a checkable claim about current code. |
  | `RS4-05` | `pkgs/id/book/research/research-data.md:12` | `id-pg` translates and refuses rather than passing raw SQL through (citing `refusal.rs`) | `pkgs/id/crates/id-pg/src/refusal.rs:1` | **holds** | Exact match: `pkgs/id/crates/id-pg/src/refusal.rs` exists in the workspace. |

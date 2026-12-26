# ID Docs Drift Audit — Slice 17: Design (Foundations, Sync, Identity, Worlds, Shells)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T04:22:43Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/design/foundations.md`, `pkgs/id/book/design/sync-fileops.md`, `pkgs/id/book/design/identity-directory-groups.md`, `pkgs/id/book/design/worlds-runtime.md`, `pkgs/id/book/design/shells-surfaces.md`
- **Total checkable behavioural/structural claims extracted**: 8
- **Verdicts**: `4` holds | `4` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                       | Claim summary                                                                                                                                                              | Code `file:line` (symbol)                                                                          | Verdict     | Disposition / Notes                                                                                                                            |
| -------- | ----------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `DCO-01` | `pkgs/id/book/design/foundations.md:58`               | The tree is a workspace of 27 crates plus the root crate (28 packages)                                                                                                     | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)`                                                 | **drifted** | fix doc: workspace now has 29 crates under `crates/` + `firmware` + root `id` = 31 packages.                                                   |
| `DCO-02` | `pkgs/id/book/design/foundations.md:59`               | The event store ships with store format marker `id.events.store.v9`                                                                                                        | `pkgs/id/crates/id-events/src/event_store/mod.rs:277 (`const FORMAT`)`                             | **holds**   | Exact match: `const FORMAT: &[u8] = b"id.events.store.v9"`.                                                                                    |
| `DCO-03` | `pkgs/id/book/design/sync-fileops.md:68`              | FileOps ships as a single implementation in `crates/id-sync/src/fileops.rs`                                                                                                | `pkgs/id/crates/id-sync/src/fileops.rs:1`                                                          | **holds**   | Exact match: `pkgs/id/crates/id-sync/src/fileops.rs` exists and owns shared file operations.                                                   |
| `DCO-04` | `pkgs/id/book/design/identity-directory-groups.md:62` | Signed artifacts ship with test vectors in `pkgs/id/test-vectors/` and directory/event crates `id-directory` and `id-events`                                               | `pkgs/id/crates/id-directory/src/lib.rs:1; `pkgs/id/crates/id-events/src/lib.rs:1``                | **holds**   | Verified: directory and event crates ship in workspace; rest of chapter is historical design record.                                           |
| `DCO-05` | `pkgs/id/book/design/worlds-runtime.md:73`            | The default build of the `id` binary uses `default = [sandbox, world]`                                                                                                     | `pkgs/id/Cargo.toml:93 (`default = ["world-state", "sandbox-exec"]`)`                              | **drifted** | fix doc: default feature names are `world-state` and `sandbox-exec`, not `sandbox` and `world`.                                                |
| `DCO-06` | `pkgs/id/book/design/worlds-runtime.md:74`            | The shell contract is at revision 15 with a four-shell conformance suite in `pkgs/id/contract/`                                                                            | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`); `shell-suite.v1.json:3` (6 shells)` | **drifted** | fix doc: contract is now revision 25 and `shell-suite.v1.json` names 6 shells (`terminal`, `browser`, `native`, `hardware`, `tui`, `android`). |
| `DCO-07` | `pkgs/id/book/design/shells-surfaces.md:9`            | `pkgs/id/contract/shell-contract.v1.json` is contract `id-shell`, version 1, revision 15                                                                                   | `pkgs/id/contract/shell-contract.v1.json:2-4 (`"revision": 25`)`                                   | **drifted** | fix doc: contract is now revision 25 (drifted by 10 revisions).                                                                                |
| `DCO-08` | `pkgs/id/book/design/shells-surfaces.md:18,69`        | `shell-suite.v1.json` names 6 shells (`terminal`, `browser`, `native`, `hardware`, `tui`, `android`), and `id-native-shell` is a workspace member but not a default member | `pkgs/id/contract/shell-suite.v1.json:3; `pkgs/id/Cargo.toml:23-85``                               | **holds**   | Exact match: all 6 shells present in `shell-suite.v1.json`, and `crates/id-native-shell` is excluded from `default-members`.                   |

## Re-runnable Verification Method

```bash
grep -n 'id.events.store.v9' pkgs/id/crates/id-events/src/event_store/mod.rs
grep -n 'default =' pkgs/id/Cargo.toml
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
grep -n '"name"' pkgs/id/contract/shell-suite.v1.json
```

## Notes

- `design/worlds-runtime.md:73` names outdated Cargo default features (`default = [sandbox, world]`) instead of `default = ["world-state", "sandbox-exec"]`.
- Both `design/worlds-runtime.md:74` and `design/shells-surfaces.md:9` still cite shell contract revision 15 (now revision 25), and `worlds-runtime.md:74` still says four-shell suite (now six shells).
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `DCO-01` | `pkgs/id/book/design/foundations.md:58` | The tree is a workspace of 27 crates plus the root crate (28 packages) | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)` | **drifted** | fix doc: workspace now has 29 crates under `crates/` + `firmware` + root `id` = 31 packages. |
  | `DCO-02` | `pkgs/id/book/design/foundations.md:59` | The event store ships with store format marker `id.events.store.v9` | `pkgs/id/crates/id-events/src/event_store/mod.rs:277 (`const FORMAT`)` | **holds** | Exact match: `const FORMAT: &[u8] = b"id.events.store.v9"`. |
  | `DCO-03` | `pkgs/id/book/design/sync-fileops.md:68` | FileOps ships as a single implementation in `crates/id-sync/src/fileops.rs` | `pkgs/id/crates/id-sync/src/fileops.rs:1` | **holds** | Exact match: `pkgs/id/crates/id-sync/src/fileops.rs` exists and owns shared file operations. |
  | `DCO-04` | `pkgs/id/book/design/identity-directory-groups.md:62` | Signed artifacts ship with test vectors in `pkgs/id/test-vectors/` and directory/event crates `id-directory` and `id-events` | `pkgs/id/crates/id-directory/src/lib.rs:1; `pkgs/id/crates/id-events/src/lib.rs:1`` | **holds** | Verified: directory and event crates ship in workspace; rest of chapter is historical design record. |
| `DCO-05` | `pkgs/id/book/design/worlds-runtime.md:73` | The default build of the `id` binary uses `default = [sandbox, world]` | `pkgs/id/Cargo.toml:93 (`default = ["world-state", "sandbox-exec"]`)` | **drifted** | fix doc: default feature names are `world-state` and `sandbox-exec`, not `sandbox` and `world`. |
| `DCO-06` | `pkgs/id/book/design/worlds-runtime.md:74` | The shell contract is at revision 15 with a four-shell conformance suite in `pkgs/id/contract/` | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`); `shell-suite.v1.json:3` (6 shells)` | **drifted** | fix doc: contract is now revision 25 and `shell-suite.v1.json` names 6 shells (`terminal`, `browser`, `native`, `hardware`, `tui`, `android`). |
| `DCO-07` | `pkgs/id/book/design/shells-surfaces.md:9` | `pkgs/id/contract/shell-contract.v1.json` is contract `id-shell`, version 1, revision 15 | `pkgs/id/contract/shell-contract.v1.json:2-4 (`"revision": 25`)` | **drifted** | fix doc: contract is now revision 25 (drifted by 10 revisions). |
| `DCO-08` | `pkgs/id/book/design/shells-surfaces.md:18,69` | `shell-suite.v1.json` names 6 shells (`terminal`, `browser`, `native`, `hardware`, `tui`, `android`), and `id-native-shell` is a workspace member but not a default member | `pkgs/id/contract/shell-suite.v1.json:3; `pkgs/id/Cargo.toml:23-85`` | **holds** | Exact match: all 6 shells present in `shell-suite.v1.json`, and `crates/id-native-shell` is excluded from `default-members`. |

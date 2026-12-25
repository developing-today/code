# ID Docs Drift Audit — Slice 23: Research Part 3 (Lifecycle, Releases, Apps Backlog, Apps, Archive)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T04:50:29Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/lifecycle.md`, `pkgs/id/book/research/releases.md`, `pkgs/id/book/research/research-apps-backlog.md`, `pkgs/id/book/research/research-apps.md`, `pkgs/id/book/research/research-archive.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `4` holds | `1` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                                                                | Code `file:line` (symbol)                                                                                                                                                                            | Verdict          | Disposition / Notes                                                                               |
| -------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------- |
| `RS3-01` | `pkgs/id/book/research/lifecycle.md:89-97`          | Cites `id-directory/src/keyset.rs`, `src/backup.rs`, `id-directory/src/recovery.rs`, `id-cli/src/commands/keyset_recovery.rs`, `id-native-shell/src/providers.rs`, and `id-core/src/namespace_definition.rs` | `pkgs/id/crates/id-directory/src/{keyset,recovery}.rs; `pkgs/id/src/backup.rs`; `id-cli/src/commands/keyset_recovery.rs`; `id-native-shell/src/providers.rs`; `id-core/src/namespace_definition.rs`` | **holds**        | Exact match: all six cited source files exist at their documented paths.                          |
| `RS3-02` | `pkgs/id/book/research/releases.md:15,25`           | ID subflake exposes `id-web` and `id-lib` packages; scene/audio/widget contracts landed at shell-contract revisions 13, 14, and 15                                                                           | `pkgs/id/flake.nix:49,1262 (`id-web`, `id-lib`); `pkgs/id/contract/shell-contract.v1.json:4``                                                                                                        | **holds**        | Subflake package names hold; revisions 13–15 are stated as historical landing milestones.         |
| `RS3-03` | `pkgs/id/book/research/research-apps-backlog.md:26` | First-app sticky-notes/did-it PoC landed in PR #12707 (2026-11-22)                                                                                                                                           | `pkgs/id/src/lib.rs:243 (`pub mod didit`)`                                                                                                                                                           | **holds**        | Confirmed: `didit` module ships in the root `id` crate.                                           |
| `RS3-04` | `pkgs/id/book/research/research-apps.md:7`          | `pkgs/id/apps/` holds roughly forty apps                                                                                                                                                                     | `pkgs/id/apps/ (66 app subdirectories on disk)`                                                                                                                                                      | **drifted**      | fix doc: `pkgs/id/apps/` now holds 66 packaged apps (dated 2026-12-03 note is stale by +26 apps). |
| `RS3-05` | `pkgs/id/book/research/research-apps.md:85-87`      | Cites example apps `pkgs/id/examples/roc-text-counter`, `roc-screen`, and `roc-grid`                                                                                                                         | `pkgs/id/examples/{roc-text-counter,roc-screen,roc-grid}`                                                                                                                                            | **holds**        | Exact match: all three example app directories exist.                                             |
| `RS3-06` | `pkgs/id/book/research/research-archive.md:31,38`   | Historical archive audit summarizing #2056 child-issue counts and signed-artifact cutover                                                                                                                    | `doc/ (historical archive synthesis)`                                                                                                                                                                | **unverifiable** | Point-in-time archive synthesis; no live code constant or path drifted.                           |

## Re-runnable Verification Method

```bash
ls -1 pkgs/id/apps | wc -l
grep -n 'pub mod didit' pkgs/id/src/lib.rs
test -f pkgs/id/crates/id-directory/src/keyset.rs && test -f pkgs/id/src/backup.rs && echo OK
```

## Notes

- `research/research-apps.md:7` states `pkgs/id/apps/` holds roughly forty apps; the directory now holds 66.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS3-01` | `pkgs/id/book/research/lifecycle.md:89-97` | Cites `id-directory/src/keyset.rs`, `src/backup.rs`, `id-directory/src/recovery.rs`, `id-cli/src/commands/keyset_recovery.rs`, `id-native-shell/src/providers.rs`, and `id-core/src/namespace_definition.rs` | `pkgs/id/crates/id-directory/src/{keyset,recovery}.rs; `pkgs/id/src/backup.rs`; `id-cli/src/commands/keyset_recovery.rs`; `id-native-shell/src/providers.rs`; `id-core/src/namespace_definition.rs`` | **holds** | Exact match: all six cited source files exist at their documented paths. |
| `RS3-02` | `pkgs/id/book/research/releases.md:15,25` | ID subflake exposes `id-web` and `id-lib` packages; scene/audio/widget contracts landed at shell-contract revisions 13, 14, and 15 | `pkgs/id/flake.nix:49,1262 (`id-web`, `id-lib`); `pkgs/id/contract/shell-contract.v1.json:4`` | **holds** | Subflake package names hold; revisions 13–15 are stated as historical landing milestones. |
  | `RS3-03` | `pkgs/id/book/research/research-apps-backlog.md:26` | First-app sticky-notes/did-it PoC landed in PR #12707 (2026-11-22) | `pkgs/id/src/lib.rs:243 (`pub mod didit`)` | **holds** | Confirmed: `didit` module ships in the root `id` crate. |
  | `RS3-04` | `pkgs/id/book/research/research-apps.md:7` | `pkgs/id/apps/` holds roughly forty apps | `pkgs/id/apps/ (66 app subdirectories on disk)` | **drifted** | fix doc: `pkgs/id/apps/` now holds 66 packaged apps (dated 2026-12-03 note is stale by +26 apps). |
  | `RS3-05` | `pkgs/id/book/research/research-apps.md:85-87` | Cites example apps `pkgs/id/examples/roc-text-counter`, `roc-screen`, and `roc-grid` | `pkgs/id/examples/{roc-text-counter,roc-screen,roc-grid}` | **holds** | Exact match: all three example app directories exist. |
  | `RS3-06` | `pkgs/id/book/research/research-archive.md:31,38` | Historical archive audit summarizing #2056 child-issue counts and signed-artifact cutover | `doc/ (historical archive synthesis)` | **unverifiable** | Point-in-time archive synthesis; no live code constant or path drifted. |

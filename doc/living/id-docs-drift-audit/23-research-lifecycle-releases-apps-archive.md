# ID Docs Drift Audit — Slice 23: Research Part 3 (Lifecycle, Releases, Apps Backlog, Apps, Archive)

- **Snapshot commit**: `bf04838c05d9d2403a3ef2c133e297e4e6daa739`
- **Generated (UTC)**: `2026-12-28T18:00:22Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`af50dfeb5a`, 2027-01-01 UTC):** Re-audited statically against `af50dfeb5ac72b1228ab87a87bcb3e3cb9c6a1ec` (`compiled_by_producer: false`). `RS3-04` remains open: `pkgs/id/book/research/research-apps.md:9` still states "roughly forty" apps while `git ls-tree` confirms **393** immediate-child `pkgs/id/apps/*/app.toml` manifests (`+353` lag). `RS3-02` `pkgs/id/flake.nix` package line anchors reconciled to `1791,1908` (`id-web`, `id-lib`; previously `49,1607`). `RS3-01` (6/6 files), `RS3-03` (`pub mod didit;` at `pkgs/id/src/lib.rs:295`), and `RS3-05` (3/3 example dirs) hold; `RS3-06` remains unverifiable. All 5/5 relative links resolve. Live tallies remain **4 holds | 1 drifted | 1 unverifiable**.

> **Status update (`0b24b47ded`, 2027-01-01 UTC):** Re-audited statically against `0b24b47dedd54335b21bc82918107e8fa077b1e2` (`compiled_by_producer: false`). `RS3-04` drift has **widened**: `pkgs/id/book/research/research-apps.md:9` still states `pkgs/id/apps/` holds "roughly forty" apps while `git ls-tree` now confirms **393** immediate-child `pkgs/id/apps/*/app.toml` manifests (up from `382`, widening the lag to `+353`). `RS3-03` (`pub mod didit;` at `pkgs/id/src/lib.rs:295`) and all other holds remain exact. Live tallies remain **4 holds | 1 drifted | 1 unverifiable**.

> **Status update (`bf04838c05`, 2026-12-28 UTC):** Re-audited statically against `bf04838c05d9d2403a3ef2c133e297e4e6daa739` (`compiled_by_producer: false`). `RS3-04` has been reconciled in the matrix and Notes below: `pkgs/id/apps/` holds **382** app subdirectories on disk (all `382` containing `app.toml`), while `pkgs/id/book/research/research-apps.md:9` still says "roughly forty". `RS3-01` (6/6 cited files), `RS3-02` (`flake.nix:1791,1908`), `RS3-03` (`pub mod didit;` at `pkgs/id/src/lib.rs:295`), and `RS3-05` (`research-apps.md:95-97`, 3/3 example directories) hold; `RS3-06` remains unverifiable.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/lifecycle.md`, `pkgs/id/book/research/releases.md`, `pkgs/id/book/research/research-apps-backlog.md`, `pkgs/id/book/research/research-apps.md`, `pkgs/id/book/research/research-archive.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `4` holds | `1` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                                                                | Code `file:line` (symbol)                                                                                                                                                                            | Verdict          | Disposition / Notes                                                                                                       |
| -------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `RS3-01` | `pkgs/id/book/research/lifecycle.md:89-97`          | Cites `id-directory/src/keyset.rs`, `src/backup.rs`, `id-directory/src/recovery.rs`, `id-cli/src/commands/keyset_recovery.rs`, `id-native-shell/src/providers.rs`, and `id-core/src/namespace_definition.rs` | `pkgs/id/crates/id-directory/src/{keyset,recovery}.rs`; `pkgs/id/src/backup.rs`; `id-cli/src/commands/keyset_recovery.rs`; `id-native-shell/src/providers.rs`; `id-core/src/namespace_definition.rs` | **holds**        | Exact match: all six cited source files exist at their documented paths.                                                  |
| `RS3-02` | `pkgs/id/book/research/releases.md:15,25`           | ID subflake exposes `id-web` and `id-lib` packages; scene/audio/widget contracts landed at shell-contract revisions 13, 14, and 15                                                                           | `pkgs/id/flake.nix:1791,1908` (`id-web`, `id-lib`); `pkgs/id/contract/shell-contract.v1.json:4`                                                                                                        | **holds**        | Subflake package names hold; revisions 13–15 are stated as historical landing milestones.                                 |
| `RS3-03` | `pkgs/id/book/research/research-apps-backlog.md:26` | First-app sticky-notes/did-it PoC landed in PR #12707 (2026-11-22)                                                                                                                                           | `pkgs/id/src/lib.rs:295` (`pub mod didit`)                                                                                                                                                           | **holds**        | Confirmed: `didit` module ships in the root `id` crate.                                                                   |
| `RS3-04` | `pkgs/id/book/research/research-apps.md:9`          | `pkgs/id/apps/` holds roughly forty apps                                                                                                                                                                     | `pkgs/id/apps/` (`393` immediate-child `app.toml` manifests on disk at `af50dfeb5a`)                                                                                                                 | **drifted**      | fix doc: `pkgs/id/apps/` now holds `393` packaged apps (dated 2026-12-03 note saying "roughly forty" is stale by `+353`). |
| `RS3-05` | `pkgs/id/book/research/research-apps.md:95-97`      | Cites example apps `pkgs/id/examples/roc-text-counter`, `roc-screen`, and `roc-grid`                                                                                                                         | `pkgs/id/examples/{roc-text-counter,roc-screen,roc-grid}`                                                                                                                                            | **holds**        | Exact match: all three example app directories exist.                                                                     |
| `RS3-06` | `pkgs/id/book/research/research-archive.md:31,38`   | Historical archive audit summarizing #2056 child-issue counts and signed-artifact cutover                                                                                                                    | `doc/ (historical archive synthesis)`                                                                                                                                                                | **unverifiable** | Point-in-time archive synthesis; no live code constant or path drifted.                                                   |

## Re-runnable Verification Method

```bash
ls -1 pkgs/id/apps | wc -l
grep -n 'pub mod didit' pkgs/id/src/lib.rs
test -f pkgs/id/crates/id-directory/src/keyset.rs && test -f pkgs/id/src/backup.rs && echo OK
```

## Notes

- `research/research-apps.md:9` states `pkgs/id/apps/` holds roughly forty apps; at `af50dfeb5a`, `git ls-tree` confirms `393` immediate-child `pkgs/id/apps/*/app.toml` manifests (up from `382` at `bf04838c05`).

## Related Living Specifications

- [`research-apps.md`](../../../pkgs/id/book/research/research-apps.md)
- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md)

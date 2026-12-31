# ID Docs Drift Audit — Operations: Backup, Services, Glossary, FAQ & Troubleshooting (Slice 15)

- **Snapshot commit**: `bab1fd6e3c477283bd908b459daf4fe1571d364b`
- **Generated (UTC)**: `2026-12-28T17:13:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`bab1fd6e3c`, 2026-12-28 UTC):** Re-audited statically against `bab1fd6e3c477283bd908b459daf4fe1571d364b` (`compiled_by_producer: false`). `OPS-05` now **holds** again: both `pkgs/id/book/operations/backup-and-restore.md:3,56,81` and `pkgs/id/book/operations/faq.md:39` document whole-node `IDBUNDLE/2` backup and restore under `id backup` (`create`, `verify`, `restore`, `push`, `pull`) and `id restore` (`crates/id-cli/src/cli/backup.rs`, #22035), matching `Command::Restore(RestoreArgs)` at `pkgs/id/crates/id-cli/src/cli/mod.rs:1786` (among **51** top-level `Command` variants). `OPS-01` through `OPS-04` also hold with refreshed line offsets below.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/operations/backup-and-restore.md`, `pkgs/id/book/operations/deploying-this-book.md`, `pkgs/id/book/operations/faq.md`, `pkgs/id/book/operations/glossary.md`, `pkgs/id/book/operations/services.md`, `pkgs/id/book/operations/troubleshooting.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `5` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                                    | Claim summary                                                                                                                                                           | Code `file:line` (symbol)                                                                                                                       | Verdict   | Disposition / Notes                                                                                                       |
| -------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------- |
| `OPS-01` | `pkgs/id/book/operations/backup-and-restore.md:72,133,143`         | Backup/drill workflow uses `id world journal backup`, `id host snapshots`, and `id host drill`                                                                          | `pkgs/id/crates/id-cli/src/cli/world.rs:1738,1753` (`JournalCommand::Backup`); `cli/host.rs:16,297,363` (`HostCommand::{Drill,Snapshots}`)      | **holds** | Exact match: all three CLI subcommands exist in clap enums.                                                               |
| `OPS-02` | `pkgs/id/book/operations/glossary.md:10,29,33`                     | `--world-checkpoint-every` defaults to `1000`, serve lock is `.iroh-serve.lock`, and fallback gossip topic/secret are `id-peer-discovery-v1` / `id-public-discovery-v1` | `pkgs/id/crates/id-cli/src/cli/mod.rs:641` (`world_checkpoint_every`); `id-core/src/lib.rs:232` (`SERVE_LOCK`); `id-core/src/defaults.json:3-4` | **holds** | Exact match across all three operational constants.                                                                       |
| `OPS-03` | `pkgs/id/book/operations/services.md:14-15,225,252`                | `id serve` creates `.iroh-serve.lock`, defaults `--iroh-port` to `0`, and reads `ID_WORLD_COMPILE_CACHE_LRU_BYTES`                                                      | `pkgs/id/crates/id-core/src/lib.rs:232` (`SERVE_LOCK`); `id-cli/src/cli/mod.rs:520` (`iroh_port`); `id-cli/src/commands/serve/worlds.rs:780`    | **holds** | Exact match on lock constant, ephemeral port default `0`, and env var name.                                               |
| `OPS-04` | `pkgs/id/book/operations/troubleshooting.md:95,97`                 | `id --version` prints defaults provenance on line 2 and `.iroh-serve.lock` signals an active serve                                                                      | `pkgs/id/src/main.rs:195` (`defaults_provenance`); `id-core/src/lib.rs:232` (`SERVE_LOCK`)                                                      | **holds** | Exact match.                                                                                                              |
| `OPS-05` | `pkgs/id/book/operations/backup-and-restore.md:3,56,81; faq.md:39` | Whole-node `IDBUNDLE/2` backup and restore ship under `id backup` (`create`, `verify`, `restore`, `push`, `pull`) and top-level `id restore` (`cli/backup.rs`, #22035)  | `pkgs/id/crates/id-cli/src/cli/mod.rs:1786` (`Command::Restore(RestoreArgs)`); `pkgs/id/crates/id-cli/src/cli/backup.rs`                        | **holds** | Reconciled: both `backup-and-restore.md` and `faq.md` document `id backup` and top-level `id restore`, matching live CLI. |

## Re-runnable Verification Method

```bash
grep -n 'SERVE_LOCK' pkgs/id/crates/id-core/src/lib.rs
grep -n 'ID_WORLD_COMPILE_CACHE_LRU_BYTES' pkgs/id/crates/id-cli/src/commands/serve/worlds.rs
grep -n 'Restore(RestoreArgs)' pkgs/id/crates/id-cli/src/cli/mod.rs
cat pkgs/id/crates/id-core/src/defaults.json
```

## Notes

- Completes 100% of `pkgs/id/book/operations/` (6/6 chapters).
- All 5 verified claims across the operations chapters hold verbatim at `bab1fd6e3c`, including `OPS-05` after whole-node `id backup` / `id restore` documentation landed in both `backup-and-restore.md` and `faq.md`.
## Current-main verification and living-spec pointers

Verified at `60308ebce5812fae94b181e032a3d24bc0d12e04` (2026-12-31 UTC):

- **`cli/mod.rs` growth (`OPS-02`, `OPS-03`, `OPS-05` continue to hold)**: [`pkgs/id/crates/id-cli/src/cli/mod.rs`](../../../pkgs/id/crates/id-cli/src/cli/mod.rs) now declares **52** top-level `Command` variants (up from 51 at `bab1fd6e3c`), shifting `iroh_port` to line `521`, `world_checkpoint_every` to line `642`, and `Restore(RestoreArgs)` to line `1787`.
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).

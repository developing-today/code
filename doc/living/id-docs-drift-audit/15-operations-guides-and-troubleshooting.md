# ID Docs Drift Audit — Operations: Backup, Services, Glossary, FAQ & Troubleshooting (Slice 15)

- **Snapshot commit**: `a12c9b0da6a72057a01b94a363d610e8ca26bc27` (prior snapshot `2f58ad70929e8c42cce5acc6959ba7ed04b94457`)
- **Generated (UTC)**: `2027-01-02T18:28:00Z` (prior `2027-01-02T15:36:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`a12c9b0da6`, 2027-01-02T18:28:00Z):** Re-audited statically against `a12c9b0da6a72057a01b94a363d610e8ca26bc27` (`compiled_by_producer: false`). All 5 claims (`OPS-01`–`OPS-05`) continue to **hold** (`SERVE_LOCK` at `pkgs/id/crates/id-core/src/lib.rs:233`; `pkgs/id/crates/id-cli/src/cli/mod.rs` remains at **52** top-level `Command` variants with `iroh_port` L521, `world_checkpoint_every` L642, `Restore(RestoreArgs)` L1787; `cli/world.rs:1738,1753`; `cli/host.rs:16,297,363`; `commands/serve/worlds.rs:780`; `pkgs/id/src/main.rs:195`). Reconciled Surface 4 live parity (`doc/fleet-schedule-registry.md`, `1080` lines, heading `L801` still reads `(98 entries)`): **`106/107`** top-level `on.schedule` workflows registered across **`202`** total workflows (`.github/workflows/id-mark-assets.yml` at `L920`; `.github/workflows/tofu-cloudflare.yml` remains unregistered).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/operations/backup-and-restore.md`, `pkgs/id/book/operations/deploying-this-book.md`, `pkgs/id/book/operations/faq.md`, `pkgs/id/book/operations/glossary.md`, `pkgs/id/book/operations/services.md`, `pkgs/id/book/operations/troubleshooting.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `5` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                                 | Claim summary                                                                                                                                                           | Code `file:line` (symbol)                                                                                                                       | Verdict   | Disposition / Notes                                                                                                       |
| -------- | --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------- |
| `OPS-01` | `pkgs/id/book/operations/backup-and-restore.md:73,136,146`      | Backup/drill workflow uses `id world journal backup`, `id host snapshots`, and `id host drill`                                                                          | `pkgs/id/crates/id-cli/src/cli/world.rs:1738,1753` (`JournalCommand::Backup`); `cli/host.rs:16,297,363` (`HostCommand::{Drill,Snapshots}`)      | **holds** | Exact match: all three CLI subcommands exist in clap enums.                                                               |
| `OPS-02` | `pkgs/id/book/operations/glossary.md:10,29,33`                  | `--world-checkpoint-every` defaults to `1000`, serve lock is `.iroh-serve.lock`, and fallback gossip topic/secret are `id-peer-discovery-v1` / `id-public-discovery-v1` | `pkgs/id/crates/id-cli/src/cli/mod.rs:642` (`world_checkpoint_every`); `id-core/src/lib.rs:233` (`SERVE_LOCK`); `id-core/src/defaults.json:3-4` | **holds** | Exact match across all three operational constants (`SERVE_LOCK` anchor updated `232` -> `233`).                          |
| `OPS-03` | `pkgs/id/book/operations/services.md:14-15,239,261`             | `id serve` creates `.iroh-serve.lock`, defaults `--iroh-port` to `0`, and reads `ID_WORLD_COMPILE_CACHE_LRU_BYTES`                                                      | `pkgs/id/crates/id-core/src/lib.rs:233` (`SERVE_LOCK`); `id-cli/src/cli/mod.rs:521` (`iroh_port`); `id-cli/src/commands/serve/worlds.rs:780`    | **holds** | Exact match on lock constant (`lib.rs:233`), ephemeral port default `0`, and env var name.                                |
| `OPS-04` | `pkgs/id/book/operations/troubleshooting.md:95,97`              | `id --version` prints defaults provenance on line 2 and `.iroh-serve.lock` signals an active serve                                                                      | `pkgs/id/src/main.rs:195` (`defaults_provenance`); `id-core/src/lib.rs:233` (`SERVE_LOCK`)                                                      | **holds** | Exact match (`SERVE_LOCK` anchor updated `232` -> `233`).                                                                 |
| `OPS-05` | `pkgs/id/book/operations/backup-and-restore.md:3,57; faq.md:39` | Whole-node `IDBUNDLE/2` backup and restore ship under `id backup` (`create`, `verify`, `restore`, `push`, `pull`) and top-level `id restore` (`cli/backup.rs`, #22035)  | `pkgs/id/crates/id-cli/src/cli/mod.rs:1787` (`Command::Restore(RestoreArgs)`); `pkgs/id/crates/id-cli/src/cli/backup.rs`                        | **holds** | Reconciled: both `backup-and-restore.md` and `faq.md` document `id backup` and top-level `id restore`, matching live CLI. |

## Re-runnable Verification Method

```bash
grep -n 'SERVE_LOCK' pkgs/id/crates/id-core/src/lib.rs
grep -n 'ID_WORLD_COMPILE_CACHE_LRU_BYTES' pkgs/id/crates/id-cli/src/commands/serve/worlds.rs
grep -n 'Restore(RestoreArgs)' pkgs/id/crates/id-cli/src/cli/mod.rs
cat pkgs/id/crates/id-core/src/defaults.json
```

## Notes

- Completes 100% of `pkgs/id/book/operations/` (6/6 chapters).
- All 5 verified claims across the operations chapters hold verbatim at `a12c9b0da6`, including `OPS-05` after whole-node `id backup` / `id restore` documentation landed in both `backup-and-restore.md` and `faq.md`.

## Current-main verification and living-spec pointers

Re-audited statically at `a12c9b0da6a72057a01b94a363d610e8ca26bc27` (`2027-01-02T18:28:00Z`, `compiled_by_producer: false` / `statically_audited_only`):

- **`cli/mod.rs` and operations anchors (`OPS-01`–`OPS-05` hold)**: [`pkgs/id/crates/id-cli/src/cli/mod.rs`](../../../pkgs/id/crates/id-cli/src/cli/mod.rs) continues to declare **52** top-level `Command` variants (`iroh_port` at line `521`, `world_checkpoint_every` at line `642`, and `Restore(RestoreArgs)` at line `1787`); `SERVE_LOCK` in [`pkgs/id/crates/id-core/src/lib.rs`](../../../pkgs/id/crates/id-core/src/lib.rs) is reconciled at line `233`.
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (`1080` lines, `L801` `(98 entries)`, `106/107` top-level `on.schedule` workflows registered across `202` total workflows; `.github/workflows/id-mark-assets.yml` at `L920`; `.github/workflows/tofu-cloudflare.yml` unregistered), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).

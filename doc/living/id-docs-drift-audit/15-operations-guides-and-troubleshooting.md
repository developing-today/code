# ID Docs Drift Audit — Operations: Backup, Services, Glossary, FAQ & Troubleshooting (Slice 15)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T03:58:47Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/operations/backup-and-restore.md`, `pkgs/id/book/operations/deploying-this-book.md`, `pkgs/id/book/operations/faq.md`, `pkgs/id/book/operations/glossary.md`, `pkgs/id/book/operations/services.md`, `pkgs/id/book/operations/troubleshooting.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `5` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                            | Claim summary                                                                                                                                                           | Code `file:line` (symbol)                                                                                       | Verdict   | Disposition / Notes                                                         |
| -------- | ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------- | --------------------------------------------------------------------------- |
| `OPS-01` | `pkgs/id/book/operations/backup-and-restore.md:68,131,139` | Backup/drill workflow uses `id world journal backup`, `id host snapshots`, and `id host drill`                                                                          | `pkgs/id/crates/id-cli/src/cli/world.rs:1497 (`JournalCommand`); `cli/host.rs:16` (`Snapshots`, `Drill`)`       | **holds** | Exact match: all three CLI subcommands exist in clap enums.                 |
| `OPS-02` | `pkgs/id/book/operations/glossary.md:9,26,30`              | `--world-checkpoint-every` defaults to `1000`, serve lock is `.iroh-serve.lock`, and fallback gossip topic/secret are `id-peer-discovery-v1` / `id-public-discovery-v1` | `pkgs/id/crates/id-cli/src/cli/mod.rs:604; `id-core/src/lib.rs:154`; `id-core/src/defaults.json:3-4``           | **holds** | Exact match across all three operational constants.                         |
| `OPS-03` | `pkgs/id/book/operations/services.md:14-15,194,201`        | `id serve` creates `.iroh-serve.lock`, defaults `--iroh-port` to `0`, and reads `ID_WORLD_COMPILE_CACHE_LRU_BYTES`                                                      | `pkgs/id/crates/id-core/src/lib.rs:154; `id-cli/src/cli/mod.rs:501`; `id-cli/src/commands/serve/worlds.rs:176`` | **holds** | Exact match on lock constant, ephemeral port default `0`, and env var name. |
| `OPS-04` | `pkgs/id/book/operations/troubleshooting.md:91,93`         | `id --version` prints defaults provenance on line 2 and `.iroh-serve.lock` signals an active serve                                                                      | `pkgs/id/src/main.rs:196,202 (`defaults_provenance`); `id-core/src/lib.rs:154` (`SERVE_LOCK`)`                  | **holds** | Exact match.                                                                |
| `OPS-05` | `pkgs/id/book/operations/deploying-this-book.md; faq.md`   | Book deployment and FAQ operational guidance aligns with `pkgs/id/book/` structure and `backup-and-restore.md` (no dedicated restore verb)                              | `pkgs/id/book/operations/backup-and-restore.md:77; `pkgs/id/crates/id-cli/src/cli/mod.rs:760-1945``             | **holds** | Confirmed: no top-level `id restore` verb exists in `Command`.              |

## Re-runnable Verification Method

```bash
grep -n 'SERVE_LOCK' pkgs/id/crates/id-core/src/lib.rs
grep -n 'ID_WORLD_COMPILE_CACHE_LRU_BYTES' pkgs/id/crates/id-cli/src/commands/serve/worlds.rs
cat pkgs/id/crates/id-core/src/defaults.json
```

## Notes

- Completes 100% of `pkgs/id/book/operations/` (6/6 chapters).
- All 5 verified claims across the operations chapters hold verbatim.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `OPS-01` | `pkgs/id/book/operations/backup-and-restore.md:68,131,139` | Backup/drill workflow uses `id world journal backup`, `id host snapshots`, and `id host drill` | `pkgs/id/crates/id-cli/src/cli/world.rs:1497 (`JournalCommand`); `cli/host.rs:16` (`Snapshots`, `Drill`)` | **holds** | Exact match: all three CLI subcommands exist in clap enums. |
  | `OPS-02` | `pkgs/id/book/operations/glossary.md:9,26,30` | `--world-checkpoint-every` defaults to `1000`, serve lock is `.iroh-serve.lock`, and fallback gossip topic/secret are `id-peer-discovery-v1` / `id-public-discovery-v1` | `pkgs/id/crates/id-cli/src/cli/mod.rs:604; `id-core/src/lib.rs:154`; `id-core/src/defaults.json:3-4`` | **holds** | Exact match across all three operational constants. |
| `OPS-03` | `pkgs/id/book/operations/services.md:14-15,194,201` | `id serve` creates `.iroh-serve.lock`, defaults `--iroh-port` to `0`, and reads `ID_WORLD_COMPILE_CACHE_LRU_BYTES` | `pkgs/id/crates/id-core/src/lib.rs:154; `id-cli/src/cli/mod.rs:501`; `id-cli/src/commands/serve/worlds.rs:176`` | **holds** | Exact match on lock constant, ephemeral port default `0`, and env var name. |
  | `OPS-04` | `pkgs/id/book/operations/troubleshooting.md:91,93` | `id --version` prints defaults provenance on line 2 and `.iroh-serve.lock` signals an active serve | `pkgs/id/src/main.rs:196,202 (`defaults_provenance`); `id-core/src/lib.rs:154` (`SERVE_LOCK`)` | **holds** | Exact match. |
  | `OPS-05` | `pkgs/id/book/operations/deploying-this-book.md; faq.md` | Book deployment and FAQ operational guidance aligns with `pkgs/id/book/` structure and `backup-and-restore.md` (no dedicated restore verb) | `pkgs/id/book/operations/backup-and-restore.md:77; `pkgs/id/crates/id-cli/src/cli/mod.rs:760-1945`` | **holds** | Confirmed: no top-level `id restore` verb exists in `Command`. |

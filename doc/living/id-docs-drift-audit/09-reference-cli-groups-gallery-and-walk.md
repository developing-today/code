# ID Docs Drift Audit — Reference: CLI Groups, Identity, Gallery & Walk (Slice 09)

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T02:32:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (2026-12-28, verified at `b24876d4d3`)**: Live CLI enum check surfaced one verdict drift and two broken table rows since the 2026-12-10 (`82cb70e4a5`) snapshot:
>
> - `GRP-08` **drifted**: `GalleryCommand` in `pkgs/id/crates/id-cli/src/cli/gallery.rs:24-105` grew from `9` subcommands to **12** variants.
> - `GRP-01`–`GRP-05` and `GRP-09` hold (`groups.rs`, `login.rs:199,205,208,233`, `setup.rs`, `MatchAuditCommand` = `2`, `WalkCommand` = `6`).
> - Fixed unescaped `|` characters in `GRP-01` and `GRP-08` that split those table rows across extra columns, and removed a corrupted duplicate copy of the Claim Verification Matrix that had been appended under `## Notes`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/reference/cli-groups-identity.md`, `pkgs/id/book/reference/cli-gallery-walk.md`
- **Total checkable behavioural/structural claims extracted**: 9
- **Verdicts**: `9` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                           | Claim summary                                                                                                                                                         | Code `file:line` (symbol)                                                                  | Verdict   | Disposition / Notes                                                                                                                          |
| -------- | --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | --------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `GRP-01` | `pkgs/id/book/reference/cli-groups-identity.md:34`        | `group create --template` accepts `normal` or `friendship` and defaults to `normal`                                                                                   | `pkgs/id/crates/id-cli/src/cli/groups.rs:18,84` (`GroupCommand`, `GroupTemplate`)          | **holds** | Exact match: `default_value = "normal"`.                                                                                                     |
| `GRP-02` | `pkgs/id/book/reference/cli-groups-identity.md:103`       | `group add --role` defaults to `read`                                                                                                                                 | `pkgs/id/crates/id-cli/src/cli/groups.rs:42 (`GroupCommand`)`                              | **holds** | Exact match: `default_value = "read"`.                                                                                                       |
| `GRP-03` | `pkgs/id/book/reference/cli-groups-identity.md:1034,1151` | `keyset revoke --reason` defaults to `revoked`; `keyset recovery request --reason` defaults to `lost every key`                                                       | `pkgs/id/crates/id-cli/src/cli/mod.rs:2086,2162`                                           | **holds** | Exact match on both default reason strings.                                                                                                  |
| `GRP-04` | `pkgs/id/book/reference/cli-groups-identity.md:1416-1424` | `login serve` defaults: `--bind 127.0.0.1:8787`, `--dir .id-login`, `--ttl 300`, `--oidc-leeway 60`                                                                   | `pkgs/id/crates/id-cli/src/cli/login.rs:199,205,208,232 (`LoginCommand`)`                  | **holds** | Exact match on all 4 `login serve` defaults.                                                                                                 |
| `GRP-05` | `pkgs/id/book/reference/cli-groups-identity.md:1452-1453` | `setup` defaults: `--key-file .id-native-key`, `--journal .id-genesis`                                                                                                | `pkgs/id/crates/id-cli/src/cli/setup.rs:12,15,27,30 (`NATIVE_KEY_FILE`, `GENESIS_DIR`)`    | **holds** | Exact match on both constants and clap defaults.                                                                                             |
| `GRP-06` | `pkgs/id/book/reference/cli-groups-identity.md:1490`      | `peers` defaults: `--depth 1`, `--max-peers 1000`, `--timeout 30`                                                                                                     | `pkgs/id/crates/id-cli/src/cli/mod.rs:1877,1882,1885 (`Command::Peers`)`                   | **holds** | Exact match on all 3 `peers` defaults.                                                                                                       |
| `GRP-07` | `pkgs/id/book/reference/cli-groups-identity.md:1555`      | `moderation` subscriptions JSON accepts `clock_skew_secs` (example `300`)                                                                                             | `pkgs/id/crates/id-cli/src/cli/moderation.rs:57; `commands/moderation.rs:131,295``         | **holds** | Exact match: `clock_skew_secs` parsed as whole seconds, tested with `300`.                                                                   |
| `GRP-08` | `pkgs/id/book/reference/cli-gallery-walk.md:166`          | `gallery` exposes 9 subcommands and `posture` accepts `open` or `reviewed`                                                                                            | `pkgs/id/crates/id-cli/src/cli/gallery.rs:24,67-71` (`GalleryCommand`, `AdmissionPosture`) | **holds** | Exact match at 2026-12-10 snapshot (9 variants `Remove`..`Tag` and `open`/`reviewed` posture; see 2026-12-28 status update for 12 variants). |
| `GRP-09` | `pkgs/id/book/reference/cli-gallery-walk.md:232,280`      | `match-audit` has 2 subcommands (`export-tic-tac-toe`, `verify`); `walk` has 6 subcommands (`init`, `write`, `read`, `reports`, `serve`, `sync`) with no feature gate | `pkgs/id/crates/id-cli/src/cli/match_audit.rs:9; `cli/walk.rs:18`; `cli/mod.rs:1570-1575`` | **holds** | Exact match: 2 `MatchAuditCommand` variants and 6 `WalkCommand` variants, un-gated in `Command`.                                             |

## Re-runnable Verification Method

```bash
grep -n 'default_value' pkgs/id/crates/id-cli/src/cli/groups.rs pkgs/id/crates/id-cli/src/cli/login.rs pkgs/id/crates/id-cli/src/cli/setup.rs
grep -n 'clock_skew_secs' pkgs/id/crates/id-cli/src/cli/moderation.rs pkgs/id/crates/id-cli/src/commands/moderation.rs
grep -n 'pub enum ' pkgs/id/crates/id-cli/src/cli/gallery.rs pkgs/id/crates/id-cli/src/cli/match_audit.rs pkgs/id/crates/id-cli/src/cli/walk.rs
```

## Notes

- All 9 verified claims across `cli-groups-identity.md` and `cli-gallery-walk.md` hold verbatim against `id-cli`.

## Current-main verification and living-spec pointers

Verified at `60308ebce5812fae94b181e032a3d24bc0d12e04` (2026-12-31 UTC):

- **`GRP-08` drift confirmed (`8` holds | `1` drifted)**: [`pkgs/id/crates/id-cli/src/cli/gallery.rs`](../../../pkgs/id/crates/id-cli/src/cli/gallery.rs) exposes **12** `GalleryCommand` variants (`Remove`, `Refuse`, `Reinstate`, `Approve`, `Pending`, `Transparency`, `Posture`, `ResponseHours`, `Tag`, `Tombstone`, `Tombstones`, `SyncTombstones`), superseding the earlier 2026-12-10 "All 9 verified claims hold verbatim" note above.
- **Holding CLI enums**: [`walk.rs`](../../../pkgs/id/crates/id-cli/src/cli/walk.rs) (`WalkCommand`: 6 variants) and [`match_audit.rs`](../../../pkgs/id/crates/id-cli/src/cli/match_audit.rs) (`MatchAuditCommand`: 2 variants) continue to hold.
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).

# ID Docs-vs-Code Drift Audit — Concepts: Sync, Replication, and File Core

- **Snapshot commit**: `eccb7daa80dc68363de089403b03a0a21823868b` (prior snapshot `c0f75384b5`)
- **Generated (UTC)**: `2027-01-01T08:36:00Z` (prior `2027-01-01T03:37:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`eccb7daa80dc`, 2027-01-01 UTC):** Re-audited statically against `eccb7daa80dc68363de089403b03a0a21823868b` (`compiled_by_producer: false`). All 11 checkable claims continue to **hold** (`11` holds | `0` drifted | `1` unverifiable):
>
> - **`SYF-05` (`holds`)**: `pkgs/id/book/concepts/sync.md:37` accurately states that `crates/id-sync/src/fileops.rs` presents bulleted module-doc invariants (`# Semantics` and `# Name and archive contract`) with no numbered Rule 1–3 list.
> - Holding constants verified at `eccb7daa80dc`: `META_ALPN = b"/iroh-meta/3"` at `pkgs/id/crates/id-sync/src/protocol.rs:770` (`SYF-01`), `MetaClient` at `pkgs/id/crates/id-cli/src/meta_client.rs:31` (`SYF-02`), `ENVELOPE_ALPN = b"/id-envelope/1"` at `pkgs/id/crates/id-sync/src/envelope_net.rs:35` (`SYF-03`), `id world replica --world` default `"lobby"` at `pkgs/id/crates/id-cli/src/cli/world.rs:1206` (`SYF-06`), `STORE_PATH = ".iroh-store"` at `pkgs/id/crates/id-store/src/store.rs:75` (`SYF-07`), `pub mod fileops` at `pkgs/id/src/lib.rs:306` (`SYF-09`), and `REGISTRY_FILE` / `REGISTRY_VERSION = 1` at `pkgs/id/crates/id-store/src/tags.rs:201,204` (`SYF-10`).
> - `SYF-12` holds with expanded archive-path rule: `archive_tag_timestamp` (`pkgs/id/crates/id-sync/src/fileops.rs:201`; `ReservedArchiveName` at `:84`) matches both `{stem}.archive.{digits}` and directory-form `.archive/{digits}/{rest}` (`archive_tag_timestamp_directory_form` at `fileops.rs:988`).
> - Reconciled stale matrix line anchors and cleaned up nested-backtick code spans across `SYF-01`–`SYF-12`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/concepts/sync.md`, `pkgs/id/book/concepts/file-core.md`
- **Total checkable behavioural/structural claims extracted**: 12
- **Verdicts**: `11` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                         | Claim summary                                                                                                                                                                                    | Code `file:line` (symbol)                                                                                            | Verdict          | Disposition / Notes                                                                                                                           |
| -------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `SYF-01` | `pkgs/id/book/concepts/sync.md:19`      | Meta protocol ALPN is `/iroh-meta/3` (`META_ALPN = b"/iroh-meta/3"` in `id-sync::protocol`)                                                                                                      | `pkgs/id/crates/id-sync/src/protocol.rs:770` (`pub const META_ALPN: &[u8] = b"/iroh-meta/3";`)                       | **holds**        | Exact match.                                                                                                                                  |
| `SYF-02` | `pkgs/id/book/concepts/sync.md:19`      | `MetaClient` lives in `id-cli` (choosing between running serve via `.iroh-serve.lock` and in-process local node)                                                                                 | `pkgs/id/crates/id-cli/src/meta_client.rs:31` (`pub enum MetaClient`)                                                | **holds**        | Exact match.                                                                                                                                  |
| `SYF-03` | `pkgs/id/book/concepts/sync.md:23`      | Friend envelope ALPN is `/id-envelope/1`                                                                                                                                                         | `pkgs/id/crates/id-sync/src/envelope_net.rs:35` (`pub const ENVELOPE_ALPN: &[u8] = b"/id-envelope/1";`)              | **holds**        | Exact match.                                                                                                                                  |
| `SYF-04` | `pkgs/id/book/concepts/sync.md:31,33`   | FileOps archives replaced/renamed bindings as `{name}.archive.{unix-ts}`, stamps `archive.owner`, `archive.rename`, `archive.replace`, and refuses per-archive delete with `ReservedArchiveName` | `pkgs/id/crates/id-sync/src/fileops.rs:84,201,343` (`ReservedArchiveName`, `archive_tag_timestamp`)                  | **holds**        | Exact match.                                                                                                                                  |
| `SYF-05` | `pkgs/id/book/concepts/sync.md:37`      | States that `fileops.rs` carries bulleted module-doc invariants (`# Semantics`, `# Name and archive contract`) and no numbered Rule 1–3 list                                                     | `pkgs/id/crates/id-sync/src/fileops.rs:16-44` (bulleted invariants in module doc, no numbered Rule 1-3)              | **holds**        | Resolved: stale 'laptop checkout unreachable' note removed from `sync.md:37`; book matches `fileops.rs`.                                      |
| `SYF-06` | `pkgs/id/book/concepts/sync.md:47`      | `id world replica --world <NAME>` defaults to `lobby`                                                                                                                                            | `pkgs/id/crates/id-cli/src/cli/world.rs:1206` (`#[arg(long, env = "ID_WORLD", default_value = "lobby")]`)            | **holds**        | Exact match.                                                                                                                                  |
| `SYF-07` | `pkgs/id/book/concepts/file-core.md:7`  | `STORE_PATH = ".iroh-store"` in `id-store`                                                                                                                                                       | `pkgs/id/crates/id-store/src/store.rs:75` (`pub const STORE_PATH: &str = ".iroh-store";`)                            | **holds**        | Exact match.                                                                                                                                  |
| `SYF-08` | `pkgs/id/book/concepts/file-core.md:11` | Marks iroh-blobs blob hash algorithm name as **unverified** against survey sources                                                                                                               | `pkgs/id/crates/id-store/src/store.rs` (delegates to `iroh_blobs::Hash`, 32-byte BLAKE3)                             | **unverifiable** | Doc explicitly flags external `iroh-blobs` algorithm name as unverified by internal surveys; `iroh_blobs::Hash` is a 32-byte / 64-hex digest. |
| `SYF-09` | `pkgs/id/book/concepts/file-core.md:17` | FileOps lives in `crates/id-sync/src/fileops.rs` (facade path `src/fileops.rs`)                                                                                                                  | `pkgs/id/crates/id-sync/src/fileops.rs`, `pkgs/id/src/lib.rs:306` (`pub mod fileops`)                                | **holds**        | Exact match.                                                                                                                                  |
| `SYF-10` | `pkgs/id/book/concepts/file-core.md:55` | Tag namespace registry file is `.iroh-meta/registry.json` with `REGISTRY_VERSION = 1` in `crates/id-store/src/tags.rs`                                                                           | `pkgs/id/crates/id-store/src/tags.rs:201,204,259,657` (`REGISTRY_FILE`, `REGISTRY_VERSION = 1`)                      | **holds**        | Exact match.                                                                                                                                  |
| `SYF-11` | `pkgs/id/book/concepts/file-core.md:65` | Collision-bumped archive naming uses `{name}.archive.{ts}`, `{ts+1}`, etc.                                                                                                                       | `pkgs/id/crates/id-sync/src/fileops.rs` (`format!("{name}.archive.{suffix}")`)                                       | **holds**        | Exact match.                                                                                                                                  |
| `SYF-12` | `pkgs/id/book/concepts/file-core.md:69` | Archive reservation rejects `{stem}.archive.{digits}` with `ReservedArchiveName` iff suffix is all ASCII digits parsing as `u64` (rejecting overflow and non-digits like `.archive.draft`)       | `pkgs/id/crates/id-sync/src/fileops.rs:84,201,988` (`archive_tag_timestamp`, `archive_tag_timestamp_directory_form`) | **holds**        | Exact match: `rsplit_once(".archive.")` + `parse::<u64>()` with non-empty stem plus directory-form `.archive/{digits}/{rest}`.                |

## Re-runnable Verification Method

```bash
# Verify ALPNs, STORE_PATH, tag registry version, and FileOps archive rules
grep -n 'META_ALPN' pkgs/id/crates/id-sync/src/protocol.rs
grep -n 'ENVELOPE_ALPN' pkgs/id/crates/id-sync/src/envelope_net.rs
grep -n 'STORE_PATH' pkgs/id/crates/id-store/src/store.rs
grep -nE 'REGISTRY_FILE|REGISTRY_VERSION' pkgs/id/crates/id-store/src/tags.rs
grep -nE 'ReservedArchiveName|archive_tag_timestamp' pkgs/id/crates/id-sync/src/fileops.rs
```

## Notes

- Core wire constants, store paths, and FileOps archive reservation rules hold cleanly against live code.
- `SYF-05` is resolved: `sync.md:37` explicitly documents that `fileops.rs` uses bulleted module-doc invariants (`# Semantics` and `# Name and archive contract`) rather than a numbered Rule 1–3 list.

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 GitHub Actions schedules re-audited at `eccb7daa80dc`: `97/98` scheduled workflows matched across `193` workflows; [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` remains pending registry addition while the registry is locked).
- Scheduled `id` and drift verification workflows: [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, cron `17 7 * * *` UTC, `workflow_dispatch`), [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *` UTC, `workflow_dispatch`), and [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`).
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).

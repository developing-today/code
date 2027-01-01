# ID Docs Drift Audit -- Slice 53: Crates `id-directory` and `id-events` Module Docs

- **Snapshot commit**: `5e18816f727d0e8f2af43d467df324941a924d5a` (initial snapshot `5fcf846e23eb504d43f5d20c0ae797739c33fb94`)
- **Generated (UTC)**: `2027-01-01T06:27:00Z` (originally `2026-12-29T06:44:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`5e18816f72`, 2027-01-01 UTC):** Re-audited statically against `5e18816f727d0e8f2af43d467df324941a924d5a` (`compiled_by_producer: false`). `DE-01` drift persists (`pkgs/id/crates/id-directory/Cargo.toml:9-15` header comment still omits `id-grants`, while `Cargo.toml:26-32` declares all 5 workspace `id-*` dependencies); `id-directory` (`17` `pub mod` at `src/lib.rs:27-43`) and `id-events` (`15` `pub mod` at `src/lib.rs:39-53`, `pub use id_core::port;` at `:37`) continue to hold verbatim. Live tallies remain **7 holds | 1 drifted | 0 unverifiable**.

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-directory/Cargo.toml:1-45` (header comment, features, dependencies)
  - `pkgs/id/crates/id-directory/src/lib.rs:1-26` (crate module docs and dependency contract)
  - `pkgs/id/crates/id-events/Cargo.toml:1-42` (header comment, features, dependencies)
  - `pkgs/id/crates/id-events/src/lib.rs:1-38` (crate module docs and port re-export)
- **Claims extracted**: `8`
- **Verdicts**: `7` holds | `1` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID      | Doc `file:line`                                                | Claim Summary                                                                                                             | Code Evidence (`file:line`)                                                                                                                                                                                                                                                                                                                                                | Verdict     | Disposition                                                              |
| ------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------ |
| `DE-01` | `pkgs/id/crates/id-directory/Cargo.toml:9-15`                  | Header comment lists workspace dependencies as `id-core`, `id-caps`, `id-events`, and `id-sync` (never `id-worlds`).      | `pkgs/id/crates/id-directory/Cargo.toml:26-32` also declares `id-grants = { path = "../id-grants" }` (matching `id-directory/src/lib.rs:18`); `id-worlds` is absent.                                                                                                                                                                                                       | **drifted** | Add `id-grants` to the header comment in `id-directory/Cargo.toml:9-15`. |
| `DE-02` | `pkgs/id/crates/id-directory/src/lib.rs:17-25`                 | `id-directory` depends on `id-core`, `id-caps`, `id-events`, `id-grants`, and `id-sync` -- never on `id-worlds`.          | `pkgs/id/crates/id-directory/Cargo.toml:26-32` declares those exact 5 workspace `id-*` dependencies and no `id-worlds`.                                                                                                                                                                                                                                                    | **holds**   | None                                                                     |
| `DE-03` | `pkgs/id/crates/id-directory/src/lib.rs:6-15`                  | Crate docs enumerate the directory cluster, identity keyset modules, and guardian-recovery modules.                       | `pkgs/id/crates/id-directory/src/lib.rs:27-43` exports 17 `pub mod` items (`directory`, `directory_auth`, `directory_log`, `directory_mail`, `directory_view`, `invite`, `invites`, `keyset`, `keyset_explain`, `keyset_file`, `keyset_pairing`, `recovery`, `recovery_flow`, `recovery_relay`, `recovery_view`, `restored_key`, `seitan`); 17/17 are documented verbatim. | **holds**   | None                                                                     |
| `DE-04` | `pkgs/id/crates/id-directory/Cargo.toml:17-18`                 | `id-directory` defines `default = []` and includes the `id-atlas-notes-access` binary.                                    | `pkgs/id/crates/id-directory/Cargo.toml:17-18` and `pkgs/id/crates/id-directory/src/bin/id-atlas-notes-access.rs` match.                                                                                                                                                                                                                                                   | **holds**   | None                                                                     |
| `DE-05` | `pkgs/id/crates/id-events/Cargo.toml:17-23`                    | `id-events` links `id-core` and `id-store` only (`id-caps` not yet linked; `default = []`).                               | `pkgs/id/crates/id-events/Cargo.toml:22-31` declares `default = []` and only `id-core` and `id-store` among workspace `id-*` crates.                                                                                                                                                                                                                                       | **holds**   | None                                                                     |
| `DE-06` | `pkgs/id/crates/id-events/src/lib.rs:7-31`                     | Crate docs enumerate all event-store, group-fold, writer-set, sync-gating, admission, residency, and attestation modules. | `pkgs/id/crates/id-events/src/lib.rs:39-53` exports 15 `pub mod` items (`admission`, `attestation`, `entity_creation`, `event_store`, `event_sync`, `graph_admission`, `groups`, `idset`, `link_creation`, `local_claims`, `local_events`, `pull_policy`, `residency_routes`, `residency_sync`, `world_access`); 15/15 are documented verbatim.                            | **holds**   | None                                                                     |
| `DE-07` | `pkgs/id/crates/id-events/src/lib.rs:35-37`                    | Re-exports `id_core::port` for the `event-log` port contract.                                                             | `pkgs/id/crates/id-events/src/lib.rs:37` declares `pub use id_core::port;`.                                                                                                                                                                                                                                                                                                | **holds**   | None                                                                     |
| `DE-08` | `pkgs/id/crates/id-events/src/lib.rs:7-20`; `Cargo.toml:14-17` | `id-events` sits strictly below `id-groups` and `id-worlds` with no upward workspace dependency.                          | `pkgs/id/crates/id-events/Cargo.toml` has no dependency on `id-groups` or `id-worlds`.                                                                                                                                                                                                                                                                                     | **holds**   | None                                                                     |

## Re-runnable Verification Method

```bash
grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/crates/id-directory/src/lib.rs
grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/crates/id-events/src/lib.rs
sed -n '1,18p' pkgs/id/crates/id-directory/Cargo.toml
cargo test -p id-directory -p id-events
python3 scripts/docs-check/check_books.py --book id --strict-no-baseline
```

## Related Living Specifications

- [`id-directory/Cargo.toml`](../../../pkgs/id/crates/id-directory/Cargo.toml) and [`id-directory/src/lib.rs`](../../../pkgs/id/crates/id-directory/src/lib.rs)
- [`id-events/src/lib.rs`](../../../pkgs/id/crates/id-events/src/lib.rs)
- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 3 retired Jules schedule L722–L731 verified at `01c84174f865`: 0 active/orphaned Jules schedule files; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked)
- Scheduled drift/docs verification workflows: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC)

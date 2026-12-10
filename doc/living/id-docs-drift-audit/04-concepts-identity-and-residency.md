# ID Docs-vs-Code Drift Audit — Concepts: Identity, Directory, and Residency

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T00:53:36Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/concepts/identity-directory.md`, `pkgs/id/book/concepts/residency.md`
- **Total checkable behavioural/structural claims extracted**: 10
- **Verdicts**: `8` holds | `1` drifted | `1` unverifiable

## Claim Verification Matrix

| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `IDR-01` | `pkgs/id/book/concepts/identity-directory.md:5` | `KEY_FILE = ".iroh-key"` and `CLIENT_KEY_FILE = ".iroh-key-client"` are constants in `id-core` | `pkgs/id/crates/id-core/src/lib.rs:142,148 (`KEY_FILE`, `CLIENT_KEY_FILE`)` | **holds** | Exact match (and `SERVE_LOCK = ".iroh-serve.lock"` at line 154). |
| `IDR-02` | `pkgs/id/book/concepts/identity-directory.md:39` | Home-server directory lives in `id-directory` (17 public modules) | `pkgs/id/crates/id-directory/src/lib.rs (`pub mod` = 17)` | **holds** | Exact match: 17 `pub mod` declarations. |
| `IDR-03` | `pkgs/id/book/concepts/identity-directory.md:41` | `directory.jsonl` has 17 `DirectoryEntry` kinds (`account_signed_up` through `friend_removal_noted`) | `pkgs/id/crates/id-directory/src/directory.rs:147-292 (`pub enum DirectoryEntry`, 17 variants)` | **holds** | Exact match across all 17 variants. |
| `IDR-04` | `pkgs/id/book/concepts/identity-directory.md:43` | Directory defines `Level`, `Tier`, and account key domain `id-account-v1` | `pkgs/id/crates/id-directory/src/directory.rs:38,45,63 (`KEY_DOMAIN = b"id-account-v1"`, `Level`, `Tier`)` | **holds** | Exact match. |
| `IDR-05` | `pkgs/id/book/concepts/identity-directory.md:51` | Event-log group model is in `id-events::groups` and enforcement remainder (`blob_gate`, `encryption`, `groups`) is in `id-groups` | `pkgs/id/crates/id-events/src/lib.rs & pkgs/id/crates/id-groups/src/lib.rs (`pub mod` = 3)` | **holds** | Exact match. |
| `IDR-06` | `pkgs/id/book/concepts/residency.md:7` | Residency vocabulary lives in `id-core` (`residency`, `residency_inventory`, `boundary`, `boundary_surfaces`, `sanctions`, `sanctions_store`), facade re-exports `id::residency`, and `id-events` owns `residency_routes` and `residency_sync` | `pkgs/id/crates/id-core/src/lib.rs, pkgs/id/src/lib.rs, pkgs/id/crates/id-events/src/lib.rs` | **holds** | Exact match across all 3 crates. |
| `IDR-07` | `pkgs/id/book/concepts/residency.md:9` | Marks exact field list inside `[residency]` and `[[boundaries]]` in `crates/id-cli/src/server_config/boundaries.rs` as unverified in this chapter | `pkgs/id/crates/id-cli/src/server_config/boundaries.rs` | **unverifiable** | Chapter intentionally defers field-level schema enumeration to `reference/configuration.md`. |
| `IDR-08` | `pkgs/id/book/concepts/residency.md:27` | `crates/id-core/src/migration_control.rs` is 1,202 lines with 17 tests | `pkgs/id/crates/id-core/src/migration_control.rs (1,202 lines, 17 `#[test]` functions)` | **holds** | Exact match to the line and test count. |
| `IDR-09` | `pkgs/id/book/concepts/residency.md:27` | States no hosted migration surface exists yet alongside `id-core`'s `migration_control` | `pkgs/id/src/hosted_migration.rs (949 lines, #3404 slice 5), `src/hosted_freeze.rs`, `src/hosted_transfer.rs`` | **drifted** | **fix doc**: While `id_core::migration_control` has no CLI/worker call site yet, `pkgs/id/src/hosted_migration.rs` (949 lines, #3404 slice 5), `hosted_freeze.rs`, and `hosted_transfer.rs` have landed in the facade and should be cross-referenced for accuracy. |
| `IDR-10` | `pkgs/id/book/concepts/residency.md:36` | Provider declaration lifecycle runs `Filed -> Admitted -> Live -> Suspended / Superseded / Stale -> Tombstoned` | `pkgs/id/crates/id-caps/src/declaration.rs:674 (`pub enum LifecycleState`)` | **holds** | Exact match. |

## Re-runnable Verification Method

```bash
# Verify key constants, DirectoryEntry variant count, and migration_control stats
grep -nE 'KEY_FILE|CLIENT_KEY_FILE|SERVE_LOCK' pkgs/id/crates/id-core/src/lib.rs
grep -n 'pub enum DirectoryEntry' pkgs/id/crates/id-directory/src/directory.rs
wc -l pkgs/id/crates/id-core/src/migration_control.rs pkgs/id/src/hosted_migration.rs
grep -c '#\[test\]' pkgs/id/crates/id-core/src/migration_control.rs
```

## Notes

- `identity-directory.md` holds cleanly on all checked constants, crate boundaries, and `DirectoryEntry` variants.
- `residency.md:27` accurately cites `migration_control.rs` (1,202 lines, 17 tests), but should cross-reference `pkgs/id/src/hosted_migration.rs` (949 lines, #3404 slice 5), `hosted_freeze.rs`, and `hosted_transfer.rs`.

# ID Docs Drift Audit -- Slice 54: Crate `id-store` Module Docs

- **Snapshot commit**: `90b89e9a1be79e314a4ab07a712a6cc479f181d2` (initial snapshot `5fcf846e23eb504d43f5d20c0ae797739c33fb94`)
- **Generated (UTC)**: `2027-01-01T07:45:00Z` (originally `2026-12-29T06:44:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`90b89e9a1b`, 2027-01-01 UTC):** Re-audited statically against `90b89e9a1be79e314a4ab07a712a6cc479f181d2` (`compiled_by_producer: false`). Both `ST-01` (`pkgs/id/crates/id-store/Cargo.toml:14-16` header comment still omits `id-grants`) and `ST-03` (`pkgs/id/crates/id-store/src/lib.rs` exports `101` `pub mod` items while `collab_graph`, `lens_catalog`, `namespace_snapshot`, `ordered_cache`, `shared_blob_reachability`, and `tiered_blobs` remain absent from `## Modules`) persist; tightened shifted `id-store/Cargo.toml` line spans (`:36-37`, `:23-58`). Live tallies remain **4 holds | 2 drifted | 0 unverifiable**.

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-store/Cargo.toml:1-65` (header comment, features, dependencies)
  - `pkgs/id/crates/id-store/src/lib.rs:1-76` (crate module docs, `## Modules` map, and root re-exports)
- **Claims extracted**: `6`
- **Verdicts**: `4` holds | `2` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID      | Doc `file:line`                                  | Claim Summary                                                                                                                                                                    | Code Evidence (`file:line`)                                                                                                                                                                                                                                                          | Verdict     | Disposition                                                                            |
| ------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- | -------------------------------------------------------------------------------------- |
| `ST-01` | `pkgs/id/crates/id-store/Cargo.toml:13-16`       | Header comment states `id-store` depends on `id-core` only and never on `id-events`.                                                                                             | `pkgs/id/crates/id-store/Cargo.toml:36-37` depends on both `id-core` and `id-grants` (matching `id-store/src/lib.rs:18`); `id-events` non-dependency still holds.                                                                                                                    | **drifted** | Update `id-store/Cargo.toml:13-16` comment to include `id-grants` alongside `id-core`. |
| `ST-02` | `pkgs/id/crates/id-store/src/lib.rs:18-20`       | Among workspace crates, `id-store` depends on `id-core` and `id-grants` only (`default = []`).                                                                                   | `pkgs/id/crates/id-store/Cargo.toml:18-19,36-37` matches verbatim.                                                                                                                                                                                                                   | **holds**   | None                                                                                   |
| `ST-03` | `pkgs/id/crates/id-store/src/lib.rs:22-59`       | `## Modules` enumerates the public module surface of `id-store` (95 modules across 5 groups).                                                                                    | `pkgs/id/crates/id-store/src/lib.rs:77-179` declares 101 `pub mod` items (plus private `mod login_client`); 6 exported modules are missing from `## Modules`: `collab_graph`, `lens_catalog`, `namespace_snapshot`, `ordered_cache`, `shared_blob_reachability`, and `tiered_blobs`. | **drifted** | Add the 6 missing `pub mod` entries to `## Modules` in `id-store/src/lib.rs`.          |
| `ST-04` | `pkgs/id/crates/id-store/src/lib.rs:61-75`       | Root re-exports 6 sibling `id_core` modules (`port`, `content_id`, `canonical_cbor`, `id_shape`, `signed_envelope`, `stream_record`).                                            | `pkgs/id/crates/id-store/src/lib.rs:63,67,72-75` declares all 6 `pub use id_core::*` re-exports verbatim.                                                                                                                                                                            | **holds**   | None                                                                                   |
| `ST-05` | `pkgs/id/crates/id-store/src/lib.rs:115-116,181` | Encapsulates `mod login_client` with `pub use login_client::LoginHttpClient` and re-exports `store::STORE_PATH`.                                                                 | `pkgs/id/crates/id-store/src/lib.rs:115-116,181` matches verbatim.                                                                                                                                                                                                                   | **holds**   | None                                                                                   |
| `ST-06` | `pkgs/id/crates/id-store/Cargo.toml:23-58`       | Ships `p2panda-store` with `default-features = false` (no SQLite), `reqwest` blocking+rustls for `turso.rs`, Arrow/Parquet 60 for `vfs_snapshot`, and `id-ordered-cache` binary. | `pkgs/id/crates/id-store/Cargo.toml:25-26,43-44,49-58` and `pkgs/id/crates/id-store/src/bin/id-ordered-cache.rs` match verbatim.                                                                                                                                                           | **holds**   | None                                                                                   |

## Re-runnable Verification Method

```bash
grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/crates/id-store/src/lib.rs
sed -n '1,18p' pkgs/id/crates/id-store/Cargo.toml
cargo test -p id-store
python3 scripts/docs-check/check_books.py --book id --strict-no-baseline
```

## Related Living Specifications

- [`id-store/src/lib.rs`](../../../pkgs/id/crates/id-store/src/lib.rs) and [`id-store/Cargo.toml`](../../../pkgs/id/crates/id-store/Cargo.toml)
- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 3 retired Jules schedule L722–L731 verified at `01c84174f865`: 0 active/orphaned Jules schedule files; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked)
- Scheduled drift/docs verification workflows: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC)

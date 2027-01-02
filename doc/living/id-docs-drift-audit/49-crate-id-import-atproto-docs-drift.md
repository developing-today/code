# ID Docs-vs-Code Drift Audit: Slice 49 (`id-import-atproto` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b16` (Series 1; re-audited in `b234`, `b246`, `b254`, `b264`, `b271`, `b277`)
- **Base SHA:** `fa7052e9f50c04833019754ad60ee6a9b466543d` (prior snapshot `36a514abb487e123eb3c80c4cf59a2014418422b`, initial `41e314654146ddb834029316caa54f0bf3dd3119`)
- **Re-audited (UTC):** `2027-01-02T17:20:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crate:** [`pkgs/id/crates/id-import-atproto/Cargo.toml`](../../../pkgs/id/crates/id-import-atproto/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-import-atproto/src/lib.rs), [`src/main.rs`](../../../pkgs/id/crates/id-import-atproto/src/main.rs) (`src/*.rs`)
- **Summary:** 8 claims checked -- 8 holds, 0 drifted, 0 unverifiable.

> **Status update (`fa7052e9f50c`, `2027-01-02T17:20:00Z`):** Re-audited statically against `fa7052e9f50c04833019754ad60ee6a9b466543d` (`compiled_by_producer: false`). All 8 claims continue to **hold** verbatim (`id-import-atproto` remains a leaf crate with zero `id-*` dependencies, CLI binary at `src/main.rs`, 16 `pub mod` exports, and all documented Slices 1-5 symbols present). Reconciled Surface 4 parity (`doc/fleet-schedule-registry.md`, `1071` lines, heading `L792` previously `L766`): `106/107` top-level `on.schedule` workflows registered across `202` total workflows (`.github/workflows/tofu-cloudflare.yml` unregistered; `id-mark-assets.yml` registered at `L911`).

## Claim Table

| #   | Source doc                                          | Claimed behavior / surface                                                                                                                                                                      | Code / artifact evidence at base SHA                                                                               | Verdict |
| --- | --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------- |
| 1   | `Cargo.toml`                                        | Leaf crate depending on no other `id-*` workspace crate, with CLI binary `id-import-atproto` at `src/main.rs`                                                                                   | Verified in `pkgs/id/crates/id-import-atproto/Cargo.toml`: zero `id-*` dependencies and `[[bin]]` at `src/main.rs` | HOLDS   |
| 2   | `src/lib.rs`                                        | Exports 16 public modules covering Slices 1-5 (`apply`, `blobs`, `car`, `cbor`, `cid`, `did`, `error`, `live`, `live_verify`, `manifest`, `mst`, `pds`, `plc`, `repo`, `resolve`, `store_file`) | Exact match: all 16 `pub mod` declarations and corresponding `src/*.rs` files exist                                | HOLDS   |
| 3   | `src/resolve.rs` & `src/plc.rs`                     | Identity resolution (`Fetcher`, `DnsTxt`, `PLC_DIRECTORY`, `ResolvedIdentity`, `resolve_did`) and `did:plc` audit-log verification (`PlcOperation`, `VerifiedPlcLog`, `verify_log`)             | All documented symbols exist in `src/resolve.rs` and `src/plc.rs`                                                  | HOLDS   |
| 4   | `src/pds.rs` & `src/car.rs`                         | Light PDS reads (`PdsClient`, `url_encode`) and CAR v1 reading (`CarArchive`)                                                                                                                   | All documented symbols exist in `src/pds.rs` and `src/car.rs`                                                      | HOLDS   |
| 5   | `src/cbor.rs`, `src/cid.rs`, `src/mst.rs`           | DAG-CBOR (`Value`), CIDv1 (`DAG_CBOR_CODEC`, `RAW_CODEC`, `SHA2_256_CODE`, `Cid`), and MST structural verification (`key_depth`, `collect_records`, `lookup`)                                   | All documented symbols exist in `src/cbor.rs`, `src/cid.rs`, and `src/mst.rs`                                      | HOLDS   |
| 6   | `src/repo.rs` & `src/manifest.rs`                   | Verifiable repo ingest (`Commit`, `VerifiedRepo`, `ingest_car`) and provenance manifests (`ProvenanceRecord`, `ProvenanceManifest`)                                                             | All documented symbols exist in `src/repo.rs` and `src/manifest.rs`                                                | HOLDS   |
| 7   | `src/apply.rs`, `src/blobs.rs`, `src/store_file.rs` | Store application (`RecordStore`, `ApplyReport`, `apply_ingest`), blob fetching (`BlobStore`, `fetch_missing_blobs`), and file-backed store (`FileRecordStore`)                                 | All documented symbols exist in `src/apply.rs`, `src/blobs.rs`, and `src/store_file.rs`                            | HOLDS   |
| 8   | `src/live.rs` & `src/live_verify.rs`                | Live follow Slice 5 (`LiveOpAction`, `LiveEvent`, `parse_jetstream_event`, `parse_firehose_frame`, `VerifiedCommit`, `verify_firehose_commit`)                                                  | All documented symbols exist in `src/live.rs` and `src/live_verify.rs`                                             | HOLDS   |

## Drifts to Follow Up

None. All 8 checked claims in `id-import-atproto` hold against `HEAD` at `fa7052e9f50c04833019754ad60ee6a9b466543d`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 GitHub Actions schedules at `L792`, `1071` lines, re-verified at `fa7052e9f50c` (`2027-01-02T17:20:00Z`): `106/107` top-level `on.schedule` workflows registered across `202` total workflows with `1` unregistered — [`.github/workflows/tofu-cloudflare.yml`](../../../.github/workflows/tofu-cloudflare.yml), cron `23 9 * * *` UTC; note Surface 4 heading at `L792` still reads `(98 entries)`; `.github/workflows/pm-scheduled.yml` triggers on `workflow_call` (`L24`) and `workflow_dispatch` (`L41`) with no `on.schedule`, and [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) is registered at `L911`)
- Scheduled drift/docs verification workflows: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC and `workflow_dispatch`) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`push` to `main`, `17 7 * * *` UTC, and `workflow_dispatch`)

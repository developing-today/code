# ID Docs-vs-Code Drift Audit: Slice 49 (`id-import-atproto` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b16` (Series 1)
- **Base SHA:** `41e314654146ddb834029316caa54f0bf3dd3119`
- **Audited crate:** `pkgs/id/crates/id-import-atproto/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
- **Summary:** 8 claims checked -- 8 holds, 0 drifted, 0 unverifiable.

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

None. All 8 checked claims in `id-import-atproto` hold against `HEAD` at `41e314654146ddb834029316caa54f0bf3dd3119`.

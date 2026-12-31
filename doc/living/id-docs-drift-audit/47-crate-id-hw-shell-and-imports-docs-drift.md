# ID Docs-vs-Code Drift Audit: Slice 47 (`id-hw-shell`, `id-import-local`, and `id-import-notion` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b15` (Series 2; re-audited in `b234`)
- **Base SHA:** `a767c472d8b2439bf4a22430df3f8b94d07e3367` (initial snapshot `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`)
- **Re-audited (UTC):** `2026-12-31T17:20:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crates:**
  - [`pkgs/id/crates/id-hw-shell/Cargo.toml`](../../../pkgs/id/crates/id-hw-shell/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-hw-shell/src/lib.rs), [`src/thin_profile.rs`](../../../pkgs/id/crates/id-hw-shell/src/thin_profile.rs)
  - [`pkgs/id/crates/id-import-local/Cargo.toml`](../../../pkgs/id/crates/id-import-local/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-import-local/src/lib.rs), [`src/filing.rs`](../../../pkgs/id/crates/id-import-local/src/filing.rs)
  - [`pkgs/id/crates/id-import-notion/Cargo.toml`](../../../pkgs/id/crates/id-import-notion/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-import-notion/src/lib.rs) (`src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`a767c472d8`, 2026-12-31 UTC):** Re-audited statically against `a767c472d8b2439bf4a22430df3f8b94d07e3367` (`compiled_by_producer: false`). All 9 claims continue to **hold** verbatim (`id-hw-shell` exports `thin_profile` with `id-worlds` dev-only; `id-import-local` depends only on `blake3 = "1"` and `serde_json = "1"` and exports `filing`; `id-import-notion` exports all 9 documented `pub mod` modules and symbols).

## Claim Table

| #   | Source doc                                                      | Claimed behavior / surface                                                                                                                                                                                         | Code / artifact evidence at base SHA                                                                               | Verdict |
| --- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ | ------- |
| 1   | `id-hw-shell/Cargo.toml`                                        | Transport-free hardware-shell spike (`#10929`); `id-worlds` (`sandbox` feature) is dev-dependency only                                                                                                             | Verified in `pkgs/id/crates/id-hw-shell/Cargo.toml`: runtime deps are only `id` (`world`), `id-wire`, `serde_json` | HOLDS   |
| 2   | `id-hw-shell/src/lib.rs` & `thin_profile.rs`                    | Speaks F13.1 shell contract (`pkgs/id/contract/shell-contract.v1.json`) and exports `thin_profile` (`ThinError`, `encode_thin_frame`, `decode_thin_frame`, `ThinClient`)                                           | Contract file exists in `HEAD`; `pub mod thin_profile` and all 4 symbols exist in `src/thin_profile.rs`            | HOLDS   |
| 3   | `id-import-local/Cargo.toml` & `src/lib.rs`                     | Pure metadata-only local text-companion intake manifest; no network or storage crates in runtime deps                                                                                                              | Verified: runtime `[dependencies]` are only `blake3 = "1"` and `serde_json = "1"`                                  | HOLDS   |
| 4   | `id-import-local/src/lib.rs` & `src/filing.rs`                  | Exposes `ManifestEntry` and `pub mod filing` (`FilingLabel`, `FiledMetadata`, `FilingReceipt`, `FilingBatchConfirmError`, `FilingBatchUndoError`, `FilingUndoPreviewRow`)                                          | Exact match in `src/lib.rs` and `src/filing.rs`                                                                    | HOLDS   |
| 5   | `id-import-notion/src/lib.rs`                                   | Exports 9 slice modules covering Slices 2-5 (`comments`, `content`, `databases`, `export`, `export_only`, `fidelity`, `harness`, `reimport`, `rows`)                                                               | Exact match: all 9 `pub mod` declarations exist in `src/lib.rs` and every one is documented in the crate header    | HOLDS   |
| 6   | `id-import-notion/src/content.rs` & `comments.rs`               | Page/block core (`FileFetcher`, `BlockClass`, `classify_block`, `RichSpan`, `TypedReference`, `Externalised`) and comment claims (`CommentsCoverage`, `CommentClaim`, `convert_comments`)                          | All documented symbols exist in `src/content.rs` and `src/comments.rs`                                             | HOLDS   |
| 7   | `id-import-notion/src/databases.rs` & `rows.rs`                 | Database schema claims (`SchemaClaim`, `DatabaseConversion`, `convert_database`) and row notes/relations (`RowClaimKind`, `PropertyClaim`, `RelationReference`, `ExternalisedRelation`)                            | All documented symbols exist in `src/databases.rs` and `src/rows.rs`                                               | HOLDS   |
| 8   | `id-import-notion/src/export.rs` & `export_only.rs`             | Export reader (`ExportArchive`, `parse_csv`, `match_export`, `record_export_matches`) and export-only degraded mode (`DegradedKey`, `DegradedIdentity`, `export_only_manifest`, `carry_degraded_identities`)       | All documented symbols exist in `src/export.rs` and `src/export_only.rs`                                           | HOLDS   |
| 9   | `id-import-notion/src/fidelity.rs`, `reimport.rs`, `harness.rs` | Fidelity report (`FidelityReport`, `generate_report`), re-import diff/move reconciliation (`ReimportPlan`, `plan_reimport`, `rehome_moved_sources`), and acceptance harness (`HarnessOutcome`, `evaluate_harness`) | All documented symbols exist in `src/fidelity.rs`, `src/reimport.rs`, and `src/harness.rs`                         | HOLDS   |

## Drifts to Follow Up

None. All 9 checked claims across `id-hw-shell`, `id-import-local`, and `id-import-notion` hold against `HEAD` at `a767c472d8b2439bf4a22430df3f8b94d07e3367`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md) — Producer batch `20261231-210943z` (`2b300d9031e4`) statically audited [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) Surface 2 (155 data rows across 2a–2d; 112/115 referenced repo paths verified on disk) and companion Surface 4 (95/96 scheduled workflows matched; `.github/workflows/id-mark-assets.yml` missing; `compiled_by_producer: false`).

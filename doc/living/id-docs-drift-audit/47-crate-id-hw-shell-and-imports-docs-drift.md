# ID Docs-vs-Code Drift Audit: Slice 47 (`id-hw-shell`, `id-import-local`, and `id-import-notion` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b15` (Series 2; re-audited in `b245`, `b253`, `b263`, `b271`)
- **Base SHA:** `36a514abb487e123eb3c80c4cf59a2014418422b` (prior snapshot `70c038c97a1c4412d7a1fe76474be03d1088bc93`, initial `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`)
- **Re-audited (UTC):** `2027-01-02T09:42:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crates:**
  - [`pkgs/id/crates/id-hw-shell/Cargo.toml`](../../../pkgs/id/crates/id-hw-shell/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-hw-shell/src/lib.rs), [`src/thin_profile.rs`](../../../pkgs/id/crates/id-hw-shell/src/thin_profile.rs)
  - [`pkgs/id/crates/id-import-local/Cargo.toml`](../../../pkgs/id/crates/id-import-local/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-import-local/src/lib.rs), [`src/filing.rs`](../../../pkgs/id/crates/id-import-local/src/filing.rs)
  - [`pkgs/id/crates/id-import-notion/Cargo.toml`](../../../pkgs/id/crates/id-import-notion/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-import-notion/src/lib.rs) (`src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`36a514abb4`, `2027-01-02T09:42:00Z`):** Re-audited statically against `36a514abb487e123eb3c80c4cf59a2014418422b` (`compiled_by_producer: false`). All 9 claims continue to **hold** verbatim (`id-hw-shell` exports `pub mod thin_profile;` at `src/lib.rs:64` with `id-worlds` dev-only; `id-import-local` depends only on `blake3 = "1"` and `serde_json = "1"` and exports `pub mod filing;` at `src/lib.rs:11`; `id-import-notion` exports all 9 documented `pub mod` modules at `src/lib.rs:20-28`).

## Claim Table

| #   | Source doc                                                      | Claimed behavior / surface                                                                                                                                                                                         | Code / artifact evidence at base SHA                                                                                       | Verdict |
| --- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-hw-shell/Cargo.toml`                                        | Transport-free hardware-shell spike (`#10929`); `id-worlds` (`sandbox` feature) is dev-dependency only                                                                                                             | Verified in `pkgs/id/crates/id-hw-shell/Cargo.toml`: runtime deps are only `id` (`world`), `id-wire`, `serde_json`         | HOLDS   |
| 2   | `id-hw-shell/src/lib.rs` & `thin_profile.rs`                    | Speaks F13.1 shell contract (`pkgs/id/contract/shell-contract.v1.json`) and exports `thin_profile` (`ThinError`, `encode_thin_frame`, `decode_thin_frame`, `ThinClient`)                                           | Contract file exists in `HEAD`; `pub mod thin_profile;` (`src/lib.rs:64`) and all 4 symbols exist in `src/thin_profile.rs` | HOLDS   |
| 3   | `id-import-local/Cargo.toml` & `src/lib.rs`                     | Pure metadata-only local text-companion intake manifest; no network or storage crates in runtime deps                                                                                                              | Verified: runtime `[dependencies]` are only `blake3 = "1"` and `serde_json = "1"`                                          | HOLDS   |
| 4   | `id-import-local/src/lib.rs` & `src/filing.rs`                  | Exposes `ManifestEntry` and `pub mod filing` (`FilingLabel`, `FiledMetadata`, `FilingReceipt`, `FilingBatchConfirmError`, `FilingBatchUndoError`, `FilingUndoPreviewRow`)                                          | Exact match in `src/lib.rs:11` (`pub mod filing;`) and `src/filing.rs`                                                     | HOLDS   |
| 5   | `id-import-notion/src/lib.rs`                                   | Exports 9 slice modules covering Slices 2-5 (`comments`, `content`, `databases`, `export`, `export_only`, `fidelity`, `harness`, `reimport`, `rows`)                                                               | Exact match: all 9 `pub mod` declarations exist in `src/lib.rs:20-28` and every one is documented in the crate header      | HOLDS   |
| 6   | `id-import-notion/src/content.rs` & `comments.rs`               | Page/block core (`FileFetcher`, `BlockClass`, `classify_block`, `RichSpan`, `TypedReference`, `Externalised`) and comment claims (`CommentsCoverage`, `CommentClaim`, `convert_comments`)                          | All documented symbols exist in `src/content.rs` and `src/comments.rs`                                                     | HOLDS   |
| 7   | `id-import-notion/src/databases.rs` & `rows.rs`                 | Database schema claims (`SchemaClaim`, `DatabaseConversion`, `convert_database`) and row notes/relations (`RowClaimKind`, `PropertyClaim`, `RelationReference`, `ExternalisedRelation`)                            | All documented symbols exist in `src/databases.rs` and `src/rows.rs`                                                       | HOLDS   |
| 8   | `id-import-notion/src/export.rs` & `export_only.rs`             | Export reader (`ExportArchive`, `parse_csv`, `match_export`, `record_export_matches`) and export-only degraded mode (`DegradedKey`, `DegradedIdentity`, `export_only_manifest`, `carry_degraded_identities`)       | All documented symbols exist in `src/export.rs` and `src/export_only.rs`                                                   | HOLDS   |
| 9   | `id-import-notion/src/fidelity.rs`, `reimport.rs`, `harness.rs` | Fidelity report (`FidelityReport`, `generate_report`), re-import diff/move reconciliation (`ReimportPlan`, `plan_reimport`, `rehome_moved_sources`), and acceptance harness (`HarnessOutcome`, `evaluate_harness`) | All documented symbols exist in `src/fidelity.rs`, `src/reimport.rs`, and `src/harness.rs`                                 | HOLDS   |

## Drifts to Follow Up

None. All 9 checked claims across `id-hw-shell`, `id-import-local`, and `id-import-notion` hold against `HEAD` at `36a514abb487e123eb3c80c4cf59a2014418422b`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md) — Surface 4 GitHub Actions schedules re-verified at `36a514abb487` (`2027-01-02T09:42:00Z`): `100/100` `on.schedule` workflows registered across `195` total workflows (`0` unregistered; note `doc/fleet-schedule-registry.md` Surface 4 heading still reads `(98 entries)`); `.github/workflows/pm-scheduled.yml` triggers on `workflow_call` and `workflow_dispatch` (no `on.schedule`), and [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) is registered (`compiled_by_producer: false`).

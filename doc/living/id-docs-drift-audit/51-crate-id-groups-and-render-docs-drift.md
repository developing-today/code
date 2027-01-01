# ID Docs-vs-Code Drift Audit: Slice 51 (`id-groups` and `id-render` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b16` (Series 3; re-audited in `b235`, `b247`)
- **Base SHA:** `5e18816f727d0e8f2af43d467df324941a924d5a` (initial snapshot `41e314654146ddb834029316caa54f0bf3dd3119`)
- **Re-audited (UTC):** `2027-01-01T06:27:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crates:**
  - [`pkgs/id/crates/id-groups/Cargo.toml`](../../../pkgs/id/crates/id-groups/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-groups/src/lib.rs), [`src/blob_gate.rs`](../../../pkgs/id/crates/id-groups/src/blob_gate.rs)
  - [`pkgs/id/crates/id-render/Cargo.toml`](../../../pkgs/id/crates/id-render/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-render/src/lib.rs) (`src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`5e18816f72`, 2027-01-01 UTC):** Re-audited statically against `5e18816f727d0e8f2af43d467df324941a924d5a` (`compiled_by_producer: false`). All 9 claims continue to **hold** verbatim (`id-groups` depends on `id-core`/`id-events`/`id-store` and exports `blob_gate`, `encryption`, `groups`; `id-render` keeps zero `id-*` workspace dependencies, optional `accesskit-preview`, all 5 pipeline stages, all 5 data tables, and all documented `semantic_v2`/`translatability`/`tooling`/`accesskit_preview` symbols).

## Claim Table

| #   | Source doc                                            | Claimed behavior / surface                                                                                                                                                     | Code / artifact evidence at base SHA                                                                        | Verdict |
| --- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-groups/Cargo.toml`                                | Depends per design map on `id-core`, `id-store`, and `id-events`                                                                                                               | Exact match: `[dependencies]` lists `id-core`, `id-events`, and `id-store` (all `default-features = false`) | HOLDS   |
| 2   | `id-groups/src/lib.rs`                                | Exports 3 modules (`groups`, `blob_gate`, `encryption`) over the group model and fold in `id-events`                                                                           | Exact match: `pub mod blob_gate; pub mod encryption; pub mod groups;`                                       | HOLDS   |
| 3   | `id-groups/src/blob_gate.rs`                          | Blob gate policy and verdicts (`BlobPolicy`, `Request`, `decide`, `decide_with_blocks`, `decide_with_local`, `blob_events`)                                                    | All documented symbols exist in `src/blob_gate.rs`                                                          | HOLDS   |
| 4   | `id-render/Cargo.toml`                                | Standalone rendering pipeline compiler core (`#5855`, `#7918`) with zero `id-*` workspace dependencies and optional `accesskit-preview = ["dep:accesskit"]` feature            | Exact match in `pkgs/id/crates/id-render/Cargo.toml`                                                        | HOLDS   |
| 5   | `id-render/src/lib.rs`                                | Implements all 5 pipeline stages (`parse`, `validate`, `compose`, `lower`/`lower_native`/`lower_gui`/`lower_semantic`)                                                         | All stage modules exist under `pkgs/id/crates/id-render/src/`                                               | HOLDS   |
| 6   | `id-render/Cargo.toml` & `src/lib.rs`                 | Vocabularies and target mapping tables consumed as data (`vocabulary`, `assertion_vocabulary`, `web_table`, `native_table`, `gui_table`)                                       | All 5 data-table modules are exported as `pub mod` in `src/lib.rs`                                          | HOLDS   |
| 7   | `id-render/src/semantic_v2.rs` & `translatability.rs` | `semantic/2` kinds (`SEMANTIC_V2_KINDS`, `TONES`, `is_v2_kind`) and data-driven component translatability catalogue (`PORTABLE_KIND_COUNT`, `PlatformFamily`, `FidelityGrade`) | All documented symbols exist in `src/semantic_v2.rs` and `src/translatability.rs`                           | HOLDS   |
| 8   | `id-render/src/tooling.rs`                            | Author tooling rule IDs (`RULE_UNKNOWN_ELEMENT`, `RULE_UNKNOWN_ASSERTION`, `RULE_UNMAPPED_ASSERTION`, `RULE_RAW_CSS_OVERRIDE`, `RULE_PARSE`, `RULE_VALIDATION`)                | All 6 rule constants exist in `src/tooling.rs`                                                              | HOLDS   |
| 9   | `id-render/src/accesskit_preview.rs`                  | Headless AccessKit preview (`initial_tree`, `role_for_node`, `node_count`) gated on `accesskit-preview`                                                                        | All 3 functions exist in `src/accesskit_preview.rs`                                                         | HOLDS   |

## Drifts to Follow Up

None. All 9 checked claims across `id-groups` and `id-render` hold against `HEAD` at `5e18816f727d0e8f2af43d467df324941a924d5a`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 6 PM-stack process intervals L862–L933 audited at `2cdaad174836`: 17 rows, 14/14 repo-root-qualified `pm-stack/` paths verified; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked)
- Scheduled drift/docs verification workflows: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC)

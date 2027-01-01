# ID Docs-vs-Code Drift Audit: Slice 50 (`id-native-shell` and `id-pg` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b16` (Series 2; re-audited in `b235`, `b246`)
- **Base SHA:** `5b1e8ec163742a73e6cd9b713afb689988c2b0cb` (initial snapshot `41e314654146ddb834029316caa54f0bf3dd3119`)
- **Re-audited (UTC):** `2027-01-01T05:32:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crates:**
  - [`pkgs/id/crates/id-native-shell/Cargo.toml`](../../../pkgs/id/crates/id-native-shell/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-native-shell/src/lib.rs), [`src/main.rs`](../../../pkgs/id/crates/id-native-shell/src/main.rs) (`src/*.rs`)
  - [`pkgs/id/crates/id-pg/Cargo.toml`](../../../pkgs/id/crates/id-pg/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-pg/src/lib.rs) (`src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`5b1e8ec163`, 2027-01-01 UTC):** Re-audited statically against `5b1e8ec163742a73e6cd9b713afb689988c2b0cb` (`compiled_by_producer: false`). Reconciled Claim #1: `id-native-shell/Cargo.toml` `[dependencies]` now includes both `id` (`default-features = false, features = ["world"]`, line 41) and `id-core` (line 44), while `id-worlds` remains dev-only (lines 68-70). Claims #2-#9 continue to **hold** verbatim (`id-native-shell` exports all 11 `pub mod` modules, internal `session`, and `src/main.rs`; `id-pg` depends only on `serde` at runtime and exposes all 10 internal modules and documented symbols).

## Claim Table

| #   | Source doc                                                           | Claimed behavior / surface                                                                                                                                                                                          | Code / artifact evidence at base SHA                                                           | Verdict |
| --- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-native-shell/Cargo.toml`                                         | Client-only Bevy reference shell for F13.1 (`pkgs/id/contract/shell-contract.v1.json`) depending on `id` (`features = ["world"]`) and `id-core` among workspace runtime crates (with `id-worlds` dev-only)             | Verified at `Cargo.toml:41,44,68-70` (reconciled from stale "only `id-core`" wording)          | HOLDS   |
| 2   | `id-native-shell/src/lib.rs`                                         | Exports 11 public modules (`audio`, `commands`, `directory`, `events`, `form`, `offline_working_set`, `providers`, `render`, `scene`, `tag_suggestions`, `widget`) plus internal `session` and binary `src/main.rs` | Exact match in `pkgs/id/crates/id-native-shell/src/lib.rs`                                     | HOLDS   |
| 3   | `id-native-shell/src/render.rs`, `scene.rs`, `audio.rs`, `widget.rs` | Bevy surface renderers (`ScreenGrid`, `SceneRenderPlugin`, `AudioCueModel`, `WidgetControlModel`)                                                                                                                   | All documented types exist in their respective source files                                    | HOLDS   |
| 4   | `id-native-shell/src/form.rs`, `providers.rs`, `directory.rs`        | Trusted form widgets (`native_form_input_manifest`, `MAX_FORM_RESULT_BYTES`), client provider refusal codes (`REFUSAL_*`), and world directory (`WorldDirectory`, `MAX_RECENT_WORLDS`)                              | All documented symbols exist in `src/form.rs`, `src/providers.rs`, and `src/directory.rs`      | HOLDS   |
| 5   | `id-native-shell/src/tag_suggestions.rs` & `offline_working_set.rs`  | Local-only Ollama request boundary (`ollama_command`, `MAX_FILE_BYTES`) and offline working-set readiness projection (`observations_from_selected_response`)                                                        | All documented symbols exist in `src/tag_suggestions.rs` and `src/offline_working_set.rs`      | HOLDS   |
| 6   | `id-pg/Cargo.toml`                                                   | Pure PostgREST query translator and allowlist crate depending only on `serde` (zero `id-*` or network dependencies)                                                                                                 | Exact match: `[dependencies]` contains only `serde = { version = "1", features = ["derive"] }` | HOLDS   |
| 7   | `id-pg/src/lib.rs`                                                   | Internal modules `allowlist`, `error`, `json`, `mapping`, `query`, `read`, `refusal`, `registration`, `translate`, `value`                                                                                          | All 10 modules exist under `pkgs/id/crates/id-pg/src/`                                         | HOLDS   |
| 8   | `id-pg/src/allowlist.rs`, `translate.rs`, `refusal.rs`               | Collection allowlist (`CollectionAllowlist`, `DEFAULT_MAX_LIMIT`), translator (`PostgrestRequest`, `Translator`), and stable refusal codes (`RefusalCode`, `Feature`, `Refusal`)                                    | All documented symbols exist in `src/allowlist.rs`, `src/translate.rs`, and `src/refusal.rs`   | HOLDS   |
| 9   | `id-pg/src/mapping.rs`, `error.rs`, `read.rs`                        | Typed mapping (`MAPPING_VERSION`, `TYPE_NUMERIC`), grantee error collapse (`ErrorCode`, `Audience`, `Failure`), and live/materialized read seam (`ReadMode`, `Transport`)                                           | All documented symbols exist in `src/mapping.rs`, `src/error.rs`, and `src/read.rs`            | HOLDS   |

## Drifts to Follow Up

None. Claim #1 was reconciled to reflect `id` (`features = ["world"]`) alongside `id-core` in `id-native-shell/Cargo.toml:41,44`; all 9 checked claims across `id-native-shell` and `id-pg` hold against `HEAD` at `5b1e8ec163742a73e6cd9b713afb689988c2b0cb`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 6 PM-stack process intervals L862–L933 audited at `2cdaad174836`: 17 rows, 14/14 repo-root-qualified `pm-stack/` paths verified; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked)
- Scheduled drift/docs verification workflows: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC)

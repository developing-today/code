# ID Docs-vs-Code Drift Audit: Slice 50 (`id-native-shell` and `id-pg` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b16` (Series 2; re-audited in `b235`)
- **Base SHA:** `19fb77cc32ffff53e292d35e0d2389910a15a9d8` (initial snapshot `41e314654146ddb834029316caa54f0bf3dd3119`)
- **Re-audited (UTC):** `2026-12-31T18:38:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crates:**
  - [`pkgs/id/crates/id-native-shell/Cargo.toml`](../../../pkgs/id/crates/id-native-shell/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-native-shell/src/lib.rs), [`src/main.rs`](../../../pkgs/id/crates/id-native-shell/src/main.rs) (`src/*.rs`)
  - [`pkgs/id/crates/id-pg/Cargo.toml`](../../../pkgs/id/crates/id-pg/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-pg/src/lib.rs) (`src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`19fb77cc32`, 2026-12-31 UTC):** Re-audited statically against `19fb77cc32ffff53e292d35e0d2389910a15a9d8` (`compiled_by_producer: false`). All 9 claims continue to **hold** verbatim (`id-native-shell` depends only on `id-core` at runtime, exports all 11 `pub mod` modules plus `src/main.rs`; `id-pg` depends only on `serde` at runtime and exposes all 10 internal modules and documented symbols).

## Claim Table

| #   | Source doc                                                           | Claimed behavior / surface                                                                                                                                                                                          | Code / artifact evidence at base SHA                                                           | Verdict |
| --- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-native-shell/Cargo.toml`                                         | Client-only Bevy reference shell for F13.1 (`pkgs/id/contract/shell-contract.v1.json`) depending only on `id-core` among workspace runtime crates                                                                   | Verified: only `id-core` appears in `id-native-shell` `[dependencies]`                         | HOLDS   |
| 2   | `id-native-shell/src/lib.rs`                                         | Exports 11 public modules (`audio`, `commands`, `directory`, `events`, `form`, `offline_working_set`, `providers`, `render`, `scene`, `tag_suggestions`, `widget`) plus internal `session` and binary `src/main.rs` | Exact match in `pkgs/id/crates/id-native-shell/src/lib.rs`                                     | HOLDS   |
| 3   | `id-native-shell/src/render.rs`, `scene.rs`, `audio.rs`, `widget.rs` | Bevy surface renderers (`ScreenGrid`, `SceneRenderPlugin`, `AudioCueModel`, `WidgetControlModel`)                                                                                                                   | All documented types exist in their respective source files                                    | HOLDS   |
| 4   | `id-native-shell/src/form.rs`, `providers.rs`, `directory.rs`        | Trusted form widgets (`native_form_input_manifest`, `MAX_FORM_RESULT_BYTES`), client provider refusal codes (`REFUSAL_*`), and world directory (`WorldDirectory`, `MAX_RECENT_WORLDS`)                              | All documented symbols exist in `src/form.rs`, `src/providers.rs`, and `src/directory.rs`      | HOLDS   |
| 5   | `id-native-shell/src/tag_suggestions.rs` & `offline_working_set.rs`  | Local-only Ollama request boundary (`ollama_command`, `MAX_FILE_BYTES`) and offline working-set readiness projection (`observations_from_selected_response`)                                                        | All documented symbols exist in `src/tag_suggestions.rs` and `src/offline_working_set.rs`      | HOLDS   |
| 6   | `id-pg/Cargo.toml`                                                   | Pure PostgREST query translator and allowlist crate depending only on `serde` (zero `id-*` or network dependencies)                                                                                                 | Exact match: `[dependencies]` contains only `serde = { version = "1", features = ["derive"] }` | HOLDS   |
| 7   | `id-pg/src/lib.rs`                                                   | Internal modules `allowlist`, `error`, `json`, `mapping`, `query`, `read`, `refusal`, `registration`, `translate`, `value`                                                                                          | All 10 modules exist under `pkgs/id/crates/id-pg/src/`                                         | HOLDS   |
| 8   | `id-pg/src/allowlist.rs`, `translate.rs`, `refusal.rs`               | Collection allowlist (`CollectionAllowlist`, `DEFAULT_MAX_LIMIT`), translator (`PostgrestRequest`, `Translator`), and stable refusal codes (`RefusalCode`, `Feature`, `Refusal`)                                    | All documented symbols exist in `src/allowlist.rs`, `src/translate.rs`, and `src/refusal.rs`   | HOLDS   |
| 9   | `id-pg/src/mapping.rs`, `error.rs`, `read.rs`                        | Typed mapping (`MAPPING_VERSION`, `TYPE_NUMERIC`), grantee error collapse (`ErrorCode`, `Audience`, `Failure`), and live/materialized read seam (`ReadMode`, `Transport`)                                           | All documented symbols exist in `src/mapping.rs`, `src/error.rs`, and `src/read.rs`            | HOLDS   |

## Drifts to Follow Up

None. All 9 checked claims across `id-native-shell` and `id-pg` hold against `HEAD` at `19fb77cc32ffff53e292d35e0d2389910a15a9d8`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 6 PM-stack process intervals L862–L933 audited at `2cdaad174836`: 17 rows, 14/14 repo-root-qualified `pm-stack/` paths verified; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked)
- Scheduled drift/docs verification workflows: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC)

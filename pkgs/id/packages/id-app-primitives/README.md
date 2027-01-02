# `id-app-primitives`

Shared pure Roc primitives for ID applications, backed by `id-foundation` and `id-json`.

## Exported modules

- `Primitives`:
  - `AppRef`: `{ app_id, version, kind, id, canonical }`
  - `canonical_app_id`: map legacy competitor app IDs (`obsidian` -> `vault`, `jira` -> `issue-board`, `notion` -> `workspace-pages`, `phpbb` -> `forums`, `twitter` -> `microblog`, `instagram` -> `photo-feed`, `pastebin` -> `paste-vault`, `pastebin-snippet` -> `snippet-share`)
  - `canonical_uri`, `canonicalize_uri`, `parse_uri`: format, normalize, and parse `id.<app>/<version>:<kind>:<id>` URIs
  - `hash_seed`: deterministic daily seed hashing matching `qotd`
  - `normalize_slug`, `normalize_slug_or`: ASCII slug normalization via `foundation.Slug`
  - `extract_refs`: safe `[[target]]` / `![[target]]` extraction ignoring escapes, newlines, and empty targets
  - `lower_ascii`, `trim_ascii`, `json_quote`, `graph_triple`: ASCII utilities, RFC 8259 string quoting, and ID-graph triple formatting
- `OptionalCap`:
  - Guard helpers: `with_optional`, `when_granted`, `fallback_on_refused`, `from_try`, `is_granted`, `guard_wants`, `optional_result`
  - `WANTS_PROTOCOL.md §3` runtime refusal API: `CapEvent`, `CapEventDetail`, `CapHandleResult`, `WantRequest`, `parse_cap_event`, `parse_cap_event_detail`, `record_refusal`, `clear_refusal`, `is_refused`, `cap_family`, `guard_optional_wants`, `guard_wants_for_cap`, `filter_wants_caps`, `wants_unless_refused`, `degraded_notice`, `handle_cap_event`
- `Cohort`:
  - `Spec`, `default_cohort`, `cohort_for_difficulty`, `cohort_for_viewport`, `make_cohort`
  - `parse_difficulty`, `normalize_difficulty`, `normalize_aspect_ratio`, `normalize_scale_cohort`
  - `board_variant`, `is_valid_board_variant`: emits `BOARD_ID_RE`-compliant `diff:<d>`, `aspect:<w>x<h>:scale:<s>`, or `diff:<d>:aspect:<w>x<h>:scale:<s>`
  - `difficulty_multiplier_pct`, `score_multiplier_pct`, `difficulty_score_bonus`, `global_comparable_score`
  - `cohort_fields_json`, `inject_fields_json`, and endless wave/snapshot helpers

## Test

```sh
roc test --no-cache pkgs/id/packages/id-app-primitives/package.roc
roc test --no-cache pkgs/id/packages/id-app-primitives/tests/package.roc
```

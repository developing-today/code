# `id-app-primitives`

Shared pure Roc primitives for ID applications, backed by `id-foundation`.

## Exported module

- `Primitives`:
  - `AppRef`: `{ app_id, version, kind, id, canonical }`
  - `canonical_app_id`: map legacy competitor app IDs (`obsidian` -> `vault`, `jira` -> `issue-board`, `notion` -> `workspace-pages`, `phpbb` -> `forums`, `twitter` -> `microblog`, `instagram` -> `photo-feed`, `pastebin` -> `paste-vault`, `pastebin-snippet` -> `snippet-share`)
  - `canonical_uri`, `canonicalize_uri`, `parse_uri`: format, normalize, and parse `id.<app>/<version>:<kind>:<id>` URIs
  - `hash_seed`: deterministic daily seed hashing matching `qotd`
  - `normalize_slug`, `normalize_slug_or`: ASCII slug normalization via `foundation.Slug`
  - `extract_refs`: safe `[[target]]` / `![[target]]` extraction ignoring escapes, newlines, and empty targets
  - `lower_ascii`, `trim_ascii`: ASCII casing and whitespace trimming

## Test

```sh
roc test --no-cache pkgs/id/packages/id-app-primitives/tests/package.roc
```

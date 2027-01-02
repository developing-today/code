# `id-transclude`

Pure-Roc content transposition and dynamic `@ref(...)` engine, backed by BLAKE3 from `id-hash`.

## Exported module

- `Transclude`:
  - Types: `Arg`, `DirectiveKind`, `Directive`, `ParseError`, `EditMode`, `ResolvedRef`, `Manifest`, `Snapshot`, `ResolveError`, `LocalEntry`
  - `digest_str`: lowercase 64-char BLAKE3 hex digest
  - `parse_directives`, `format_directive`, `sort_args`, `canonicalize_template_body`: directive parsing (including `![[target|k=v]]` pipe args) and canonical sorted-argument formatting
  - `resolve_local_entries`, `resolve_for_body`: build deterministic BLAKE3 `List(ResolvedRef)` from local app records/entries
  - `build_manifest`: deterministic input manifest and `instantiation_sha`
  - `instantiate`, `edit_template`, `pin_snapshot`, `reopen`: explicit `Template` vs `Pinned` lifecycle (deduplicating `sha` when re-pinning embeds or `@ref`s)
  - `check_cycle`: visited-set cycle detection and `max_depth` enforcement

## Test

```sh
roc test --no-cache pkgs/id/packages/id-transclude/package.roc
roc test --no-cache pkgs/id/packages/id-transclude/tests/package.roc
```

# `id-transclude`

Pure-Roc content transposition and dynamic `@ref(...)` engine, backed by BLAKE3 from `id-hash`.

## Exported module

- `Transclude`:
  - Types: `Arg`, `DirectiveKind`, `Directive`, `ParseError`, `EditMode`, `ResolvedRef`, `Manifest`, `Snapshot`, `ResolveError`
  - `digest_str`: lowercase 64-char BLAKE3 hex digest
  - `parse_directives`, `format_directive`, `sort_args`, `canonicalize_template_body`: directive parsing and canonical sorted-argument formatting
  - `build_manifest`: deterministic input manifest and `instantiation_sha`
  - `instantiate`, `edit_template`, `pin_snapshot`, `reopen`: explicit `Template` vs `Pinned` lifecycle
  - `check_cycle`: visited-set cycle detection and `max_depth` enforcement

## Test

```sh
roc test --no-cache pkgs/id/packages/id-transclude/tests/package.roc
```

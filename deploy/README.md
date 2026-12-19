# Deploy Unit Registry (`deploy-units/v1`)

This directory holds the versioned deploy **unit** registry (`deploy/units.json`)
and its JSON Schema (`deploy/units.schema.json`). It is distinct from
`pkgs/deploy/services.nix` (the NixOS/laptop/sandbox `deployTargets` registry
from `#5766`): every `services.nix` target is cross-referenced here via
`services_nix_target` so coverage checks enforce parity across both registries.

## Files

- `deploy/units.json` — canonical ownership, dependency, shared-input, lockfile,
  tooling, IaC-input, workflow, and path-classification map (`schema:
  "deploy-units/v1"`).
- `deploy/units.schema.json` — Draft 2020-12 schema for `deploy/units.json`.

## Commands

Run via `fleet`:

```sh
fleet deploy plan --sha <40-hex-commit-sha> --format json
fleet deploy registry check --repo . --format json
```

## Editing rules

- Bump `map_version` when changing ownership, globs, shared sets, or
  dependencies that alter unit input hashes.
- Do not hardcode a SHA-256 of `deploy/units.json` in tests or docs; the
  planner hashes the raw bytes at runtime (`registry_sha256`).
- Every tracked path in the repository must be classified as owned by a unit,
  part of a `shared` set, matched by `defaults.bot_globs` / `defaults.ignored_globs`
  / `defaults.mirror_files`, or listed in `classified_paths`. Anything else is
  reported as `unmapped` and is never silently skipped (`conservative` selects
  affected/all units with status `unmapped-conservative`; `block` exits 3).
- Format JSON consistently with `biome.json` (2-space indent, lineWidth 120).

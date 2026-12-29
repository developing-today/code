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
- `deploy/workers-migration-matrix.json` — Cloudflare Workers migration
  inventory (`schema: "workers-migration-matrix/v1"`) cataloging tracked
  Workers across structural families (`a-wrapper`, `b-bespoke`,
  `c-unregistered`, `d-external`) and the orthogonal `e-baseline-missing`
  overlay (`#28197`).
- `deploy/test_workers_matrix.py` — stdlib verification test checking
  `deploy/workers-migration-matrix.json` parity against `deploy/units.json`,
  `pm-stack/platform/workers.json`, tracked `wrangler` configs, secret-name
  hygiene, and deterministic ordering.

## Commands

Run via `fleet`:

```sh
fleet deploy plan --sha <40-hex-commit-sha> --format json
fleet deploy registry check --repo . --format json
python3 deploy/test_workers_matrix.py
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

## Scheduled delivery and registry checks

[`.github/workflows/fleet-delivery.yml`](../.github/workflows/fleet-delivery.yml)
validates `deploy/units.json` (`fleet deploy registry check --registry deploy/units.json`)
and orchestrates `main` delivery on `push: [main]`, `workflow_call`, `workflow_dispatch`,
and a missed-event fallback schedule at `7,37 * * * *` (every 30 min UTC; `gate` ≤ 5 min).
This schedule is inventoried in [`doc/fleet-schedule-registry.md`](../doc/fleet-schedule-registry.md)
under Surface 4.

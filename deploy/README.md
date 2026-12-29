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

## Cloudflare tooling — the wrangler ban (#35124)

Wrangler is banned (Drew's ruling, 2026-12-28); only the `cf` CLI is used for
Cloudflare work. The census of record, the verified cf equivalent map, and the
conversion order live in
[#35124](https://github.com/developing-today/code/issues/35124); the toolchain
doc is
[`doc/platform/toolchains/cloudflare-wrangler.md`](../doc/platform/toolchains/cloudflare-wrangler.md)
(kept path; now the cf toolchain doc).

Converted and proven so far:

- **id-nav publisher** — `pkgs/id/nav-worker/scripts/publish-snapshot.sh`
  uploads via `cf r2 objects put` (PR #35122, proven end to end).
- **developing-today/nix-cache** — its own repo: dev/schema scripts and README
  converted, wrangler devDependency removed (nix-cache PR #36).

Still in flight, and deliberately **not** rewritten in the registry data
below: the per-unit `build.tool: "wrangler"` values in `deploy/units.json` and
the `wrangler_config` fields in `deploy/workers-migration-matrix.json`
describe deploy paths that still run wrangler today — the cf-worker release
system (census cluster A), the standalone deploy scripts (B), and the
token-bridge helpers (C). Each converts with its own item and live proof, and
its registry entry updates in the same change; a registry entry that claimed
`cf` before its path converted would be planning fiction. The shared set
`pkgs.cf-wrangler` keeps its name and globs until the wrangler supply
(`pkgs/wrangler/`, cluster F) retires last. The one recorded exception is
`wrangler d1 export` (cold-store reaper, cluster G): cf has no d1 export.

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

---
name: cloudflare-hosted-worker-deploy
description: Declarative Cloudflare Workers deployment and verification workflow for pkgs/id/hosted-worker (wrangler.toml vs wrangler.deploy.toml, unentitled WFP/FedRAMP bindings, GitHub Actions token selection, fail-closed smoke checks, and Surface 7 schedule registry updates). Use when deploying, updating bindings, or verifying id-hosted-worker or similar Cloudflare Workers in developing-today/code.
---

# Cloudflare Hosted Worker Deploy

## 1. Keep Test-Contract Config Separate From Live Deploy Config

- Never remove `BLOBS_FEDRAMP`, `WORLD_BLOBS_US`, `WORLD_BLOBS_EU`, or `WORLD_BLOBS_FEDRAMP` from `pkgs/id/hosted-worker/wrangler.toml`, and never reference `test-harness` in it — unit tests enforce those declarations (`test/routing.test.ts:403-419` for the `WORLD_BLOBS_*` Wrangler scaffold assertions, `test/routing.test.ts:371-378` for `BLOBS_FEDRAMP` routing, and `test/routing-boundary.test.ts:95-100` for the `test-harness` guard).
- Deploy production using the sibling `pkgs/id/hosted-worker/wrangler.deploy.toml` (`workers_dev = true`, four SQLite-backed Durable Object bindings `USERS`/`UserDO`, `TENANT_OPS`/`TenantOpsDO`, `PUBLIC_PLANE`/`PublicPlaneDO`, and `BLOB_HOLDERS`/`BlobHolderDO` with migrations `v1`–`v4`, `[vars] REGISTRY_CACHE_TTL_MS = "30000"` (#29625), Surface 7 cron triggers `23 */6 * * *` and `41 * * * *` (#17373), real `TENANCY_DB` D1 UUID with `migrations_dir = "tenancy/migrations"`, and provisioned US/EU R2 buckets `BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`).

## 2. Omit Unentitled Account Bindings Fail-Closed

- On account `234b866b99ce2b142d7963d8d139cbfa`, omit these from `wrangler.deploy.toml` until entitlements are enabled (`#28660`) so `src/routing.ts` fails closed cleanly:
  - `[[dispatch_namespaces]]` `TENANT_WORKERS` (Workers for Platforms returns HTTP 403 `code 10121`).
  - `BLOBS_FEDRAMP` / `WORLD_BLOBS_FEDRAMP` (R2 `fedramp` jurisdiction returns HTTP 403 `code 10003`).

## 3. GitHub Actions Workflow & Token Selection

- For large bundles (>300 KB) or full Wrangler deploys, deploy via `.github/workflows/id-hosted-worker-deploy.yml` (`npx --yes wrangler@4 deploy -c wrangler.deploy.toml`) with SHA-pinned `actions/checkout` and `actions/setup-node`.
- Match `id-explorer-deploy.yml` token precedence: prefer `secrets.CLOUDFLARE_CONTAINERS_TOKEN`, falling back to `secrets.CLOUDFLARE_API_TOKEN`, paired with `secrets.CLOUDFLARE_ACCOUNT_ID`, masked via `::add-mask::`.

## 4. Accurate Fail-Closed Smoke Checks

When `FRONT_DOOR_CALLERS` and `MIGRATION_OPERATOR_TOKEN` are intentionally unset:

- `GET https://id-hosted-worker.developing-today.workers.dev/v1/objects/smoke` → expect HTTP `503` with `front_door_auth_unconfigured` (or HTTP `401` once `FRONT_DOOR_CALLERS` is configured).
- `GET https://id-hosted-worker.developing-today.workers.dev/v1/internal/migrations/status` → expect HTTP `503` with `migration_operator_disabled`.

## 5. Schedule Registry Hygiene (Same-Pass)

- Before editing `doc/fleet-schedule-registry.md`, always search Surface 7 (`grep -n "Surface 7\|<worker-name>" doc/fleet-schedule-registry.md`).
- Update existing `declared; live state not verified` rows in-place (preserving section entry counts) rather than appending duplicate rows.

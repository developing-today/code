# Cold-store rehydrator — isolated private staging design (#14565)

Status: design + workflow landed by lane 0422-E (2026-12-01). This record
covers items 1–2 of #14565. Items 3 (protected production environment)
and 4 (dispatch upload → staging → promote) remain on the issue.

## Problem

PR #12569's promote workflow is fail-closed: it promotes an uploaded
Worker version only when a trusted
`cold-store-rehydrator-private-staging` run on `main` produced an
evidence artifact (`cold-store-rehydrator-private-staging-evidence` /
`evidence.json`) bound to the exact upload run, version ID, and source
SHA, attesting `isolated_private_staging: true`,
`production_secrets_used: false`, `production_resources_touched: false`.

The obvious staging routes do not work for this Worker:

- **Version URLs** — Durable Object Workers do not receive preview
  Version URLs (noted in PR #12569's upload/promote workflows), and a
  version URL would expose the endpoint publicly in any case.
- **Deploying the version to production at 0%** — touches the
  production Worker's deployment state and its production D1/DO
  bindings; that is a production operation, not staging.
- **Local `wrangler dev`** — proves the bundle runs, but not on
  Cloudflare's edge with real D1/DO bindings, which is what the
  evidence is meant to attest.

## Design: a separate staging Worker

Stage the exact uploaded code as a **different Worker** in the same
account:

- Name `cold-store-rehydrator-staging`; the production Worker
  (`cold-store-rehydrator`), its versions, and its traffic are never
  touched.
- The bundle is built from a checkout of the upload run's head SHA, and
  the workflow asserts `HEAD == worker_sha` from the upload run's
  version artifact before deploying — so the staged code is the
  uploaded code, byte-for-byte at source level.
- Bindings are staging-only, generated from `wrangler.toml` with three
  substitutions (name, D1 id, D1 name) plus `workers_dev = true` and a
  `VERSION` var set to the worker SHA:
  - **D1**: a dedicated `cold-store-manifest-staging` database (id from
    the repo variable `COLD_STORE_REHYDRATOR_STAGING_D1_ID`; the
    workflow fails closed when it is unset). The canonical manifest
    schema (`../schema.sql`, all `IF NOT EXISTS`) is applied to it
    before the smoke run.
  - **Durable Object**: `BundleFlight` under the staging Worker's own
    namespace (the `v1` migration applies to the staging Worker only).
  - **Secrets**: exactly one, `REHYDRATOR_API_KEY`, generated fresh per
    run (`openssl rand -hex 32`), set with `wrangler secret put`, and
    discarded with the run. The production `GOOGLE_*` refresh secrets
    are never set on the staging Worker; the smoke scope below never
    reaches the Drive path, so they are not needed.
- Credentials: a Worker-scoped Cloudflare token + account id from the
  `cold-store-rehydrator-staging` GitHub environment
  (`COLD_STORE_REHYDRATOR_STAGING_CF_API_TOKEN` /
  `vars.COLD_STORE_REHYDRATOR_STAGING_CF_ACCOUNT_ID`) — distinct from
  the production environment's token. The workflow fails closed when
  either is unset.
- The staging Worker is deleted (`wrangler delete`) in an
  `if: always()` step, so no staging deployment lingers after the run.

## Smoke scope (what "passed" means)

`staging-smoke.mjs` checks, against the staging Worker's workers.dev
URL captured from the deploy output:

1. `GET /health` → 200 `{ ok: true }`.
2. `GET /version` → 200 with `version == worker_sha` — the staged
   bundle is the exact commit that was uploaded.
3. `GET /fetch/<sha256>` without a bearer → 401 — the auth gate is
   wired on the staged secret.
4. `GET /fetch/<sha256>` with the staging bearer → 404 "unknown
   object" — the manifest query ran against the staging D1 and missed
   cleanly (the all-zero hash is in no manifest).

No check touches Google Drive, the production D1, or the production
Worker. Evidence is written only when all four pass.

## Evidence contract

`evidence.json` (artifact `cold-store-rehydrator-private-staging-evidence`):

```json
{
  "schema_version": 1,
  "upload_run_id": "<upload workflow run id, string>",
  "version_id": "<uploaded version id>",
  "worker_sha": "<upload run head sha>",
  "result": "passed",
  "isolated_private_staging": true,
  "production_secrets_used": false,
  "production_resources_touched": false,
  "staging_worker": "cold-store-rehydrator-staging",
  "checks": [{ "name": "...", "ok": true, "detail": "..." }]
}
```

The first eight fields are exactly the predicates PR #12569's promote
workflow checks with `jq`. `test/staging-evidence.test.mjs` is the
oracle pinning this shape: it fails if `staging-smoke.mjs`'s output
stops satisfying the promote workflow's binding checks.

## Remaining before first use

- Provision the staging D1 (`cold-store-manifest-staging`) and set
  `COLD_STORE_REHYDRATOR_STAGING_D1_ID`; create the
  `cold-store-rehydrator-staging` GitHub environment with its
  Worker-scoped token/account var (admin leg, with #14565 item 3).
- Merge PR #12569 (upload + promote) and this workflow to `main`;
  both workflows are trusted only from `main` (each validates the
  other's runs by workflow path, `workflow_dispatch` event, and
  `head_branch == main`).

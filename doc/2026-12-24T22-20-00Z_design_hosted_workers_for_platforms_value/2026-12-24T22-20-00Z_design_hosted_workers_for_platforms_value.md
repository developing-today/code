# Workers for Platforms for id hosted: what it would buy, and when to turn it on

## Intent

Drew's decision on #30203, Dec 24: Workers for Platforms stays off for now, because it costs money and the value isn't there yet. Work goes on building the features that will rely on it, each behind a path that works without it. This record says exactly what it would buy, what it would cost, and which signal would justify turning it on, so that decision can be made from numbers when the time comes.

## What it costs

Cloudflare's Workers for Platforms pricing, read Dec 24, 2026 ([pricing page](https://developers.cloudflare.com/cloudflare-for-platforms/workers-for-platforms/reference/pricing/)):

| Item     | Included                  | Beyond that              |
| -------- | ------------------------- | ------------------------ |
| Base     | $25 a month               |                          |
| Requests | 20 million a month        | $0.30 per million        |
| CPU time | 60 million CPU ms a month | $0.02 per million CPU ms |
| Scripts  | 1,000                     | $0.02 per script         |

id hosted would run one script per tenant (`tenant-d1-<database id>`, `src/tenant-worker-binding.ts`), so the base price covers the first 1,000 tenants. The cost is dominated by the $25 floor until there are hundreds of active tenants.

## What it would buy

1. **A tenant's own database.** A Worker can bind only the D1 databases named in its deploy config. Giving every tenant its own D1 database (`TENANT_DB`) therefore needs a script per tenant, and that is what a dispatch namespace provides. Without it, every tenant's data lives in its own UserDO's SQLite, which is what runs today.
2. **Isolation between tenants.** Each tenant's code runs in its own script, with its own limits and its own bindings, so a tenant routed to its script cannot reach another tenant's database by construction. The script name is the database id.
3. **A place for tenant code.** Workers for Platforms is built to run customers' own Workers. If id hosted ever runs a user's own app server-side, for example a world VM or a published Roc app with a backend, each would need exactly this.

It would not raise one tenant's ceiling. A D1 database is also capped at 10 GB and also runs its queries one at a time ([D1 limits](https://developers.cloudflare.com/d1/platform/limits/), read Dec 24), much as one UserDO does, which is 10 GB of storage ([Durable Object limits](https://developers.cloudflare.com/durable-objects/platform/limits/), read Dec 24) and roughly 2,500 events a second measured locally (`doc/2026-12-24T06-48-00Z_architecture_hosted_d1_ingest_costs/`). So a large tenant is not a reason to turn it on.

## What already works without it

- Every live tenant runs on its UserDO's SQLite store. Today's work made its reads proportional to what changed: pull pages (#30213), range flights (#30223), named heads (#30248), WebSocket watermarks (#30570, #30594) and paged heads (#30611).
- The front door caches registry rows for UserDO tenants (#29625, #30042).
- `/v1/capabilities` reports `tenant_workers` as unavailable with Cloudflare's entitlement code, and the front door routes a tenant to its script only after a verified activation record (`src/worker.ts`). So nothing tries to use the namespace while it is unbound.

## What is built and waiting for it

| Piece                             | Where                                                                                   | State                                                  |
| --------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Per-tenant script bindings        | `src/tenant-worker-binding.ts`                                                          | built, tested                                          |
| Script upload from `TenantOpsDO`  | `src/tenant-worker-upload.ts`, `doc/2026-12-06T01-43-00Z_feature_tenant_worker_upload/` | built, tested against a fake API                       |
| Activation gate in the front door | `src/worker.ts`                                                                         | built: routes only on a verified activation record     |
| Migration fence and coordinator   | `src/migration-*.ts`                                                                    | built                                                  |
| Registry cache for tenant scripts | `src/user-do.ts`, `src/tenant-ops.ts`, #30203                                           | built, tested: a script verifies through TenantOps     |
| Per-request tenant limits         | `src/tenant-worker-limits.ts`, #30975                                                   | built, tested: off until `TENANT_WORKER_LIMITS` is set |

## When to turn it on

Turn it on when any one of these holds. Each can be checked from data the hosted worker already records.

1. **There are enough paying tenants to carry the floor:** at 25 or more active paying tenants, the $25 base is a dollar a tenant or less.
2. **A feature needs per-tenant code or per-tenant database isolation:** for example server-side tenant apps, or a customer whose terms require their own database.

Until then, features that would use it are built behind the binding check and the activation gate, tested with fakes, and left inactive in production.

## Verified when

- This record is linked from #30203.
- Each feature built for the tenant script path is tested with the namespace bound in tests and unbound in production config, and production behaviour is unchanged.

## 2026-12-24T23-40-00Z Update: tenant scripts verify registry stamps

The registry cache now works for tenant scripts too, so turning WfP on no longer puts those tenants back on a central read for every request.

- A tenant script has no `TENANCY_DB`. Its UserDO now reads its central stamp from the hosted worker's `TenantOpsDO`, through a new cross-script `TENANT_OPS` binding on every uploaded script. `TenantOpsDO` answers only for the database id that the tenant's row names, and refuses the route to clients through the front door.
- The front door now sends tenant scripts the stamp. It caches a tenant script's row only after that script answers with `x-hosted-registry-verified`, so a script uploaded before this change keeps a fresh read on every request and is never routed unverified.
- A script that cannot reach `TenantOpsDO` serves as before, without the header, so the front door keeps reading fresh for it.
- Nothing changes in production, which binds no `TENANT_WORKERS`.

## 2026-12-24T23-55-00Z Update: a per-request cost cap for tenant scripts (#30975)

- A new deploy setting, `TENANT_WORKER_LIMITS` (JSON with `cpuMs` and `subRequests`), rides every tenant dispatch as Workers for Platforms custom limits. Unset means no limits. A malformed value refuses the request with `503 tenant_worker_limits_invalid` rather than dispatching unlimited.
- What it buys: a known worst case per request. At $0.02 per million CPU ms past the included allowance, a 50 ms cap means one tenant's requests can cost at most $1 of CPU per million requests, whatever they do. Without it, one runaway tenant can spend up to the platform's own per-request ceiling on every call.
- A tenant script that throws, including one stopped by its limit, is answered `503 tenant_worker_failed` with `retry-after: 5`, not a bare 500. The script's own error text goes to the logs, not the client.
- Suggested starting value when Workers for Platforms is turned on: `{"cpuMs": 50, "subRequests": 50}`, then raise it from the per-script CPU numbers in the dashboard. It is not set in `wrangler.deploy.toml` today, since no tenant scripts are bound.

## 2026-12-25T07-20-00Z Update: a daily readiness record

The first signal under "When to turn it on" is now written by the hosted worker itself. When the daily meter pass (`src/meter-rollup.ts`, #23109) has rolled up every active binding, it writes one content-free row to TENANCY_DB's `meta` table under `wfp_readiness` (`src/wfp-readiness.ts`):

- `tenants`: bindings the pass rolled up; `active_tenants`: those whose request count rose since their last rollup; `first_seen`: those with no earlier rollup to compare against.
- `daily_requests` and `projected_monthly_requests`: the day's requests across active tenants, from each binding's change since its last rollup, spread over the days between them, times 30.
- `projected_monthly_usd`: the base price plus request overage plus one script per active tenant past the included 1,000, at the Dec 24 prices above. CPU time is not metered per tenant yet, so it is left out; the per-request cap (#30975) bounds it.
- `signal_met`: true at 25 or more active tenants. The record cannot tell who pays, so this is an upper bound on the first signal, and a check of paying accounts is still needed before turning it on.

Read it with `SELECT value FROM meta WHERE name = 'wfp_readiness'` on the tenancy database. Nothing reads the row to change behaviour: it informs the decision and does not make it.

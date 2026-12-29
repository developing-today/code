# pm-dispatch-hosted

The hosted pm-dispatch control plane on Cloudflare — #16850, under
the #14866 programme. Slice 1 (#16886) proved the hosted shape; the
wake-decision slice (lane 2137-C, 2026-12-01; design recorded on
#16850) makes the hosted plane the scheduling authority over the
shared store, under the single-driver handover rule the fleet
ratified for the conductor (#16851). OpenCode-server sessions stay
laptop-launched (exempt unit); Actions exec stays as it is. The
hosted plane records and tracks — it never launches.

## What it does

- `GET /health` (alias `GET /`, unauthenticated) — the Worker's version (the
  `VERSION` var the release workflow stamps per deploy, #15793; else
  `CF_VERSION_METADATA.id` from `[version_metadata]`, or `"unknown"`) and the D1 store's reachability, probed
  live on every request. Answers 503 with `store.reachable: false`
  when the store does not answer.
- `GET /version` (unauthenticated) — `{ ok, service, version }`.
- `GET /jobs?limit=<n>&status=<s>` and `GET /jobs/<id>`
  (authenticated, route `jobs:read`) — a **read-only** list/get-one
  over the `jobs` table of the D1 `fleet-dispatch-jobs` store
  (`0beba01a-cb88-45eb-b0f6-7d69e961d04f`), reached the way #14840
  wired the store: through the **d1-gateway** Worker's `Gateway`
  service-binding entrypoint (`env.D1GW.pipeline("fleet-dispatch-jobs", …)`,
  Hrana v2 pipelines). Schema of record:
  `pkgs/fleet/book/concepts/dispatch-jobs-store.md`. This Worker
  never writes to `jobs` — the table's writers stay the
  dispatch-test client and the generic workflow.
- **The driver door** (authenticated): `GET /driver`
  (`driver:read`) — the `dispatch_driver` lease row plus the holder
  computed by the handover rule; `POST /driver/claim` and
  `POST /driver/release` (`driver:write`) — one conditional claim
  (take/renew only when the lease is absent/lapsed or already the
  claimant's; a live lease held by another driver is never
  pre-empted) and the holder's own release; `POST /cycles`
  (`driver:write`) — record one wake cycle, accepted only for the
  driver the lease currently names; `GET /wake-cycles`
  (`driver:read`) — recent `dispatch_wake_cycles` rows.
- Cron Trigger on the dispatch wake cadence (`*/15 * * * *`) — the
  **wake cycle**: claim the lease as `hosted` (lease = now + 2×
  cadence); on a held tick, evaluate the store's non-terminal jobs
  (`src/wake.ts`: `queued` → dispatch-due; `dispatched`/`running`
  un-updated >2h → stale; terminal rows never decided) and record
  one `dispatch_wake_cycles` row. On a tick where another driver
  holds a live lease, stand down — no cycle row — and write only
  the observed-holder wake state. Every tick also writes the
  heartbeat row into `dispatch_hosted_meta`. Registered in
  `doc/fleet-schedule-registry.md` (Surface 7).
- Error responses (`src/index.ts`): wrong methods on known routes
  return `405` (`{ error: "method not allowed" }`), unknown paths
  (and missing job IDs on `GET /jobs/<id>`) return `404`, and
  upstream `D1GW` store failures return `502`.

The laptop programme is one fallback claimant among others: it
claims the same lease through the driver door and resumes from the
same D1 state — that is what makes the fallback real rather than a
second system (#16850 scope item 3).

## Caller auth — fail closed

Fleet-hosted tenancy style (`pkgs/fleet/hosted-worker/src/tenancy.ts`):
callers present `Authorization: Bearer <token>`; a token is accepted
when its SHA-256 is an active record in the `CALLER_TOKEN_SHA256`
table scoped to the route (`jobs:read`, `driver:read`,
`driver:write`). The table is a deploy-time Worker var installed by
the #16850 coordinator — it is **absent from `wrangler.toml` on
purpose**: an unconfigured deployment answers 503 on every
authenticated route and nobody reads a row. Token values live in
the vault by name only; only hashes are ever configured.

## Release

Through the CF-1 versions standard:
`.github/workflows/cf-worker-versions-release.yml` with
`worker=pm-dispatch-hosted` (versions upload → versions deploy →
health gate on `/health`, marker `"service":"pm-dispatch-hosted"`).
`npm run deploy` refuses on purpose.

## Develop

```sh
bun install
bun test          # bun:test, hand-rolled fakes (house style)
bun run typecheck
bun run dev       # wrangler dev; needs a D1GW binding target
```

## Schedule & CI registry alignment

Cross-reference with [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (**Surface 4** and **Surface 7**, #16850, #16886, #17804, #15793):

- **Worker cron trigger ([`wrangler.toml`](wrangler.toml) `[triggers]`):** `*/15 * * * *` (every 15 minutes UTC) runs the hosted wake cycle in [`src/index.ts`](src/index.ts) (`scheduled`) -> [`src/wake.ts`](src/wake.ts) / [`src/jobs.ts`](src/jobs.ts).
- **Scheduled health polling:** polled every 5 minutes (`*/5 * * * *` UTC) by `pm-console-edge` via the `PM_DISPATCH_HOSTED` service binding ([`pm-stack/console/edge/wrangler.jsonc`](../console/edge/wrangler.jsonc)).
- **Nightly CI (`17 7 * * *` UTC + `workflow_dispatch`):** [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml) runs `bun test` over `pm-stack/dispatch-hosted/test/` (#17804).
- **Automatic deploy (not scheduled):** [`.github/workflows/pm-dispatch-hosted-deploy.yml`](../../.github/workflows/pm-dispatch-hosted-deploy.yml) triggers on pushes to `main` touching `pm-stack/dispatch-hosted/**` and delegates to [`.github/workflows/cf-worker-versions-release.yml`](../../.github/workflows/cf-worker-versions-release.yml).

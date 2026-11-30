# pm-dispatch-hosted

The hosted pm-dispatch control plane on Cloudflare — slice 1 of
#16850, filed as #16886, under the #14866 programme. It proves the
hosted shape **without moving any scheduling decisions**: the laptop
programme (`pm-stack/dispatch`) remains the only scheduler, and
OpenCode-server sessions stay laptop-launched (exempt unit).

## What it does

- `GET /health` (unauthenticated) — the Worker's version (the
  `VERSION` var the release workflow stamps per deploy, #15793; else
  the CF version-metadata id) and the D1 store's reachability, probed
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
  `pkgs/fleet/book/concepts/dispatch-jobs-store.md`.
- Cron Trigger on the dispatch wake cadence (`*/15 * * * *`) — writes
  **one heartbeat row** into this Worker's own `dispatch_hosted_meta`
  table. No scheduling, no launches, and no writes to `jobs`, ever.
  Registered in `doc/fleet-schedule-registry.md` (Surface 7).

## Caller auth — fail closed

Fleet-hosted tenancy style (`pkgs/fleet/hosted-worker/src/tenancy.ts`):
callers present `Authorization: Bearer <token>`; a token is accepted
when its SHA-256 is an active record in the `CALLER_TOKEN_SHA256`
table scoped to the `jobs:read` route. The table is a deploy-time
Worker var installed by the #16850 coordinator — it is **absent from
`wrangler.toml` on purpose**: an unconfigured deployment answers 503
on every authenticated route and nobody reads a row. Token values
live in the vault by name only; only hashes are ever configured.

## Release

Through the CF-1 versions standard:
`.github/workflows/cf-worker-versions-release.yml` with
`worker=pm-dispatch-hosted` (versions upload → versions deploy →
health gate on `/health`, marker `"service":"pm-dispatch-hosted"`).
`npm run deploy` refuses on purpose.

## What this slice does NOT do (acceptance remainder, #16886)

The code half landed with the package; these acceptance steps are
live-production operations and stay with the programme coordinator /
the Felix review gate under #14866:

- deploying the Worker and recording the deployed version id on #16850;
- provisioning the first caller record and reading a real `jobs` row
  back through the hosted API as evidence on #16850;
- observing the cron heartbeat at least twice on cadence.

## Develop

```sh
bun install
bun test          # bun:test, hand-rolled fakes (house style)
bun run typecheck
bun run dev       # wrangler dev; needs a D1GW binding target
```

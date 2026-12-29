# decision-events Worker (#9335 Track B)

The Cloudflare half of the decision-set event pipeline. Decision-set
activity events — `{eventId, setId, questionRef, type, payload, ts}` —
land in three places, all idempotent on `eventId`:

1. **`fleet-platform` via `d1-gateway`** (table `decision_set_events`) —
   written by the aggregator-side sync over the libSQL/Hrana HTTP
   pipeline to `https://d1-gateway.developing-today.workers.dev/db/fleet-platform`
   (`FLEET_PLATFORM_D1_URL`), with `FLEET_PLATFORM_URL` or
   `DECISION_EVENTS_TURSO_URL` available for Turso rollback, following
   the fleet-platform pattern of code#5690.
2. **D1** (this Worker's `decision-events` database, same table shape —
   see `schema.sql`).
3. **A Durable Object per set** (class `DecisionSetEvents`, keyed by
   `idFromName(setId)`) — coordinates per-set fan-out: it counts the
   set's events, remembers the latest, and pushes new batches live to
   the set's WebSocket subscribers.

## Endpoints

| Route                                    | Auth          | Purpose                                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `POST /events` (alias `/webhook`)        | shared secret | Accept an event batch: `{events: [...]}` (or a bare array / single event). Stores new events in D1, fans them out to each set's Durable Object, returns `{accepted, inserted, duplicates, errors, fanout}`.                                                                                                                                                                                                 |
| `GET /sets?limit=`                       | shared secret | List every set the Worker holds events for, newest activity first (`limit` defaults to 200, max 1000). Returns `{count, sets}` with per-set `{setId, events, firstTs, lastTs, lastEventId, lastType}`. The edge reads this to discover open sets without a machine (#13491).                                                                                                                                |
| `GET /sets/<setId>/events?limit=&after=` | shared secret | Read a set's events back from D1, in `(ts, event_id)` order; the response's `nextAfter` is the composite cursor for the next page (see below).                                                                                                                                                                                                                                                              |
| `GET /sets/<setId>/state`                | shared secret | The set's Durable Object state merged with D1's stored count.                                                                                                                                                                                                                                                                                                                                               |
| `PUT /sets/<setId>/definitions`          | shared secret | Publish the set's question definitions (one sanitized document per set; `src/definitions.ts` is the contract — the set's page token and answer free text never cross). Re-publishing identical content is a no-op.                                                                                                                                                                                          |
| `GET /sets/<setId>/definitions`          | shared secret | Read back the stored definitions document (plus `storedAt`), or 404 when the aggregator has not published this set. The edge reads this so questions are readable with no machine (#13491).                                                                                                                                                                                                                 |
| `POST /sets/<setId>/answers`             | shared secret | Record answer submissions (`{submissions: [...]}`, the laptop submit shape) against the stored definitions — the answer write path at the edge (#13491). Each applied ruling joins the definitions as the question's resolution summary and is appended to the set's events and fanned out; returns per-submission `{outcomes, applied, eventIds, fanout}`. 404 when no definitions are stored for the set. |
| `GET /sets/<setId>/stream`               | shared secret | WebSocket upgrade routed to the set's Durable Object; subscribers get `{type:"decision-events", setId, events}` per new batch, plus the current state on connect. Send `ping` → `pong`, `state` → current state.                                                                                                                                                                                            |
| `GET /health`                            | none          | Liveness, whether the webhook secret is configured, and the deployed `VERSION` (or `unknown` until deployment supplies it).                                                                                                                                                                                                                                                                                 |

Read-back pagination: pass the previous page's `nextAfter` value as
`after` to get the next page. The cursor is composite — `<ts>|<eventId>`,
the (ts, event_id) pair of the page's last event — so paging returns
every event exactly once, including groups of events that share one
timestamp (#9614). `nextAfter` is null on an empty page. A bare ISO
timestamp is still accepted as `after` with its legacy meaning
(strictly after that ts, skipping any remaining same-ts events).

Auth is the shared secret as `Authorization: Bearer <secret>` or the
`X-Webhook-Secret` header, compared in constant time. With no secret
configured the Worker fails closed (503 on every data route).

## Producer side

`pm-stack/aggregator/scripts/sync-decision-events.ts` drains the
aggregator's decision-event outbox (JSONL) to both this Worker and
`fleet-platform` via `d1-gateway` (overridable to Turso via `FLEET_PLATFORM_URL` or `DECISION_EVENTS_TURSO_URL`).
Credentials are resolved **by name** only:

- `fleet-platform` gateway/Turso token (legacy name): `turso.fleet-platform-rw-token`
- Webhook secret: `cloudflare.decision-events.webhook-secret`

## GitHub Actions release (#9335 Track B)

Production code deploys run from `.github/workflows/decision-events-worker-deploy.yml` on changes to this Worker on `main`, or by manually dispatching that workflow on `main`. The workflow tests and type-checks the Worker, deploys with `VERSION` set to the full `GITHUB_SHA`, tags the Worker version with the first 12 SHA characters, records the full SHA in its version message, and fails unless `/health` reports that exact SHA. Cloudflare Actions secrets are `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`.

Alongside the automatic deploy, a manual versioned release path exists:
`.github/workflows/decision-events-worker-release.yml` from `main`. It
builds and checks the Worker offline, uploads a version with
`cf workers versions create`, and optionally promotes the selected
version to 100% with `cf workers deployments create`. The `promote`
workflow input defaults to false, so a run can upload a version without
changing the active deployment.

The release uses `cf@1.1.0` and Wrangler `4.173.1`, the compatible
Build Output toolchain pinned in this package. The programmatic
`cloudflare.config.ts` is the deployment declaration; `wrangler.toml`
continues to support local Wrangler development and tests. Both retain
Worker `decision-events`, compatibility date `2025-09-15`,
`workers_dev = true`, D1 binding `DB` to database ID
`68ade85e-6835-46a8-af6a-a9f2f2d966ae`, DO binding `SET_EVENTS` to class
`DecisionSetEvents`, and SQLite storage. `wrangler.toml` retains the
existing `v1` migration declaration; the release's offline parity check
asserts that it is unchanged. The Worker has no custom domain or custom
route configured.

### GitHub environment prerequisites

Configure the protected GitHub Environment `decision-events-production`
with:

- Variable `CLOUDFLARE_ACCOUNT_ID`, set to the account that already owns
  the `decision-events` Worker and the configured D1 database.
- Secret `CLOUDFLARE_API_TOKEN`, scoped to that account and permitted to
  read Worker/D1 identity, upload Worker versions, and create Worker
  deployments.
- Required reviewers before any version upload or promotion.

The Worker and D1 database must already exist in that account. This
workflow deliberately does not create either resource or alter D1 schema
or Durable Object migration state. If the Worker does not exist,
`cf workers versions create` cannot bootstrap it; stop and handle that
separately. `WEBHOOK_SECRET` must already be installed on the Worker
before producer cutover, and its value stays in the secret store.

The release changes the Worker version/deployment only. It does not
submit decision events, change producer settings, apply SQL, modify
custom routes/domains, or retire the Turso sink. Producer cutover still
requires a separate decision: verify `/health` reports the secret
configured, check the aggregator outbox/state with `--dry-run`, confirm
the exact `workers.dev` URL and credentials, then explicitly approve
the first real sync. With the webhook URL set, the aggregator defaults
to writing to both Turso and this Worker.

Initial database provisioning and the webhook secret remain operator setup:

```sh
# Token by name, piped — never on disk/argv (fleet cf pattern):
fleet secrets get cloudflare.api-token-day-to-day | \
  python3 ~/tools/cloudflare/cf-authed.py d1 create --name decision-events
# put the returned database_id in wrangler.toml + cloudflare.config.ts, then
# apply the schema. cf d1 query takes the database id (not the name) and
# has no --file input; full-line -- comments are stripped first because
# cf's --sql parser rejects them (the nix-cache workaround):
fleet secrets get cloudflare.api-token-day-to-day | \
  python3 ~/tools/cloudflare/cf-authed.py d1 query 68ade85e-6835-46a8-af6a-a9f2f2d966ae \
    --sql "$(grep -v '^[[:space:]]*--' schema.sql)"
# Webhook secret: the value travels via a 0600 temp file and cf's @file
# input — never argv, no trailing newline added:
tmp=$(mktemp -d)
fleet secrets get cloudflare.decision-events.webhook-secret > "$tmp/value"
chmod 600 "$tmp/value"
fleet secrets get cloudflare.api-token-day-to-day | \
  python3 ~/tools/cloudflare/cf-authed.py workers secrets update WEBHOOK_SECRET \
    --worker decision-events --text @"$tmp/value"
shred -u "$tmp/value"; rmdir "$tmp"
```

## Schedule / cron & CI posture

- **Worker crons**: `wrangler.toml` and `cloudflare.config.ts` declare no `[triggers]` / `crons`, and `src/index.ts` exports no `scheduled` handler — `decision-events` is strictly webhook/request-driven.
- **Upstream sync timer**: `pm-decision-events-sync.timer` (`OnUnitActiveUSec=5min,OnBootUSec=2min` on laptop user systemd) runs `pm-stack/aggregator/scripts/sync-decision-events.ts` to drain the outbox to Turso and this Worker (tracked in `doc/fleet-schedule-registry.md`, Surface 2b).
- **Nightly CI tests**: `.github/workflows/pm-stack-tests.yml` runs daily at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch`, executing `pm-stack/decision-events-worker/test/*.test.ts` (tracked in `doc/fleet-schedule-registry.md`, Surface 4).
- **Deploy workflows**: Automatic deploys on `main` run via `.github/workflows/decision-events-worker-deploy.yml` (push to `pm-stack/decision-events-worker/**`, `pm-stack/platform/workers.json`, or the workflow file, plus `workflow_dispatch`); manual versioned releases run via `.github/workflows/decision-events-worker-release.yml` (`workflow_dispatch`).

## Tests

```sh
bun test                 # contract tests for src/events.ts (no CF runtime needed)
npm run typecheck        # TypeScript types from generated config
npm run test:release     # offline target/version selection tests
./node_modules/.bin/cf workers versions create --worker decision-events \
  --tag offline-local --message "offline Build Output check" --dry-run
npm run check:build-output # checks D1, DO, migration, and route invariants
```

# d1-gateway

A Cloudflare Worker that answers the Turso/libSQL remote protocol
(Hrana JSON pipelines, `/v2/pipeline` and `/v3/pipeline`) from Cloudflare
D1, so a Turso client moves to D1 by changing its URL:

    https://d1-gateway.developing-today.workers.dev/db/<database>

Clients append `/v2/pipeline` as they do for Turso and send their existing
`turso.<database>` token as the bearer; the Worker accepts a token when its
SHA-256 is listed for that database in `TOKEN_SHA256` (`cloudflare.config.ts`
is the deployment source of truth for the `cf` versions flow under `#35124`;
`wrangler.jsonc` remains in the tree as the migration record and must be kept
in step whenever bindings change).
Workers in the account can instead bind the `Gateway` entrypoint and call
`env.D1GW.pipeline("<database>", body)`. This existing entrypoint remains
broad and is not restricted to voice-line callers. A separate
`VoiceLineGateway` entrypoint is available to service bindings intended for the
voice-line ledger; it accepts only the exact canonical name
`voice-line-ledger` and delegates to that D1 binding. This is a database-name
capability boundary, not caller identity or authorization. Callers opt into
this narrowed entrypoint via a `[[services]]` binding targeting
`entrypoint = "VoiceLineGateway"` (for example, `D1GW` in
`pm-stack/voice-line-worker/wrangler.toml`). Changes to this
Worker's source are included in its normal push-to-main auto-deployment flow.

Semantics D1 imposes (see src/hrana.js): no batons, so nothing outlives one
request (no TEMP tables across requests); `BEGIN ... COMMIT` inside one
pipeline, and Hrana batches shaped BEGIN / statements / conditional COMMIT /
ROLLBACK, run as one atomic D1 batch; at most 100 bound parameters per
statement and 100 KB per statement (D1 limits).

Deployments run through `.github/workflows/d1-gateway-deploy.yml` on pushes to
`main` touching `pkgs/d1-gateway/**` or `.github/workflows/d1-gateway-deploy.yml`,
and on manual `workflow_dispatch`. The workflow builds and tests the Worker,
stages a new version at 0%, checks that `/version` reports the merge commit,
then promotes it to 100%. If that check fails, the previous version stays in
service. To roll back, dispatch the workflow manually with `rollback_version`
set to the existing version ID.

To check the Worker and its `cf` deploy wrapper locally without deploying,
run `nix build .#d1Gateway .#d1GatewayDeploy --print-build-logs` from the repo root.
Do not run `deploy.sh` directly; production deployments go through Actions.

Copying a Turso database in: `infra/fleet-queue-backup/bin/export_to_d1.py
--source-url https://<db>-dezren39.aws-us-east-1.turso.io --d1-name <db>`
with that database's token in TURSO_QUEUE_TOKEN.

## HTTP endpoints (`src/http.js`)

| Route                                                        | Auth                                                            | Result                                                                                                                              |
| ------------------------------------------------------------ | --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `GET /version`                                               | none                                                            | `200` `{"ok": true, "service": "d1-gateway", "version": "<VERSION or unknown>"}`; `405` on non-`GET` (#15793)                       |
| `GET /health`, `GET /`                                       | none                                                            | `200` `{"ok": true, "service": "d1-gateway", "version": "<CF_VERSION_METADATA.id or null>", "databases": [...]}`                    |
| `GET /db/<name>/v2`, `GET /db/<name>/`                       | none                                                            | `200` `"ok"` version probe; `404` for an unknown database binding                                                                   |
| `GET /db/<name>/v3`                                          | none                                                            | `404` `{"error": "v3 is not served; use v2"}` so `@libsql/client` stays on v2 (v3 cursors are not served)                           |
| `POST /db/<name>/v2/pipeline`, `POST /db/<name>/v3/pipeline` | `Authorization: Bearer <token>` matching `TOKEN_SHA256[<name>]` | `200` Hrana pipeline result; `401` on missing/invalid token (or empty allowlist); `400` on non-JSON body; `500` on pipeline failure |

## Read coalescing (#36376)

A few allowlisted scan-shaped polling reads (whole-table `tasks`
aggregates, the aggregator's whole-table `agg_usage_snapshots` read,
the github-ci mirror schema probe, the ainventory sheet expansion)
are cached for 15–60s in `src/read-cache.js`, keyed by database,
normalized SQL, and arguments with timestamps bucketed to the TTL
window. Storage is the Cache API with an in-isolate fallback, plus
in-flight coalescing. Claim picks, point reads, and all writes
bypass the cache; a write does not invalidate (the allowlisted
readers are aggregates/snapshots whose writers land far more often
than the TTLs). Companion covering indexes for the point-query
shapes live in `pkgs/fleet/migrations/0030_d1_polling_indexes.sql`
(fleet-queue) and
`pm-stack/shared-schema/migrations/20270102_0001_d1_polling_indexes.up.sql`
(fleet-platform), applied live 2027-01-02.

## Tests

```sh
npm test   # node --experimental-sqlite --test test/*.test.mjs (hrana, rpc, version, read-cache)
```

## Schedule & CI registry alignment

Cross-reference with `doc/fleet-schedule-registry.md` (Surface 7, #15793):

- **Worker runtime & cron triggers:** `cloudflare.config.ts` (and `wrangler.jsonc`) sets `compatibilityDate: "2026-10-25"`, `workersDev: true`, `placement: { mode: "smart" }` (ENAM co-location), `limits: { cpuMs: 300000 }`, `observability: { enabled: true }`, `VERSION` (`process.env.GITHUB_SHA ?? "unknown"`), `CF_VERSION_METADATA`, and **no cron triggers** (`triggers.crons` absent). This Worker is purely request-driven over its 6 D1 database bindings (`DB_FLEET_QUEUE`, `DB_FLEET_PLATFORM`, `DB_FLEET_DISPATCH_JOBS`, `DB_FLEET_MIRROR`, `DB_VOICE_LINE_LEDGER`, `DB_BEDSIDE_AND_AWAY`).
- **Scheduled health polling:** polled every 5 minutes (`*/5 * * * *` UTC) by `pm-console-edge` via the `D1_GATEWAY` service binding (`pm-stack/console/edge/wrangler.jsonc`).
- **CI / deployment:** `.github/workflows/d1-gateway-deploy.yml` runs on pushes to `main` touching `pkgs/d1-gateway/**` or `.github/workflows/d1-gateway-deploy.yml` and on `workflow_dispatch` (optional `rollback_version` input; no `schedule` trigger and no `pull_request` trigger).

# github-ci Worker

The GitHub webhook receiver (developing-today/code#5693). It writes
over the libSQL `/v2/pipeline` client to Cloudflare D1 via the `D1GW`
service binding (`d1-gateway` Worker, moved from Turso 2026-11-25 in
`wrangler.toml`, with direct Turso HTTP still supported); it is the
sole receiver for every fleet repo.

## Shape

- `src/index.ts` — HMAC-SHA256 gate (Web Crypto), routing,
  workflow_run ingest, and the Cloudflare `scheduled()` cron handler
  dispatching both `[triggers]` crons in `wrangler.toml`. The gate is
  unconditional (#6936): with `GITHUB_WEBHOOK_SECRET` unset or empty,
  every POST is rejected 503 "webhook secret not configured" before
  any write — the Worker fails closed, never open.
- `src/policy.ts` — the v4 ingest policy as pure functions:
  completed runs only, conclusion != skipped, raw payload kept
  only for failures, dedupe_key `github:<repo>:<run>:<attempt>:<action>`.
- `src/turso.ts` — minimal libSQL `/v2/pipeline` client with typed
  args (no string interpolation), routed through the `D1GW` service
  binding (`d1-gateway` Worker) when `TURSO_PLATFORM_URL` /
  `TURSO_QUEUE_URL` use `d1gw://<db>` (moved 2026-11-25 in
  `wrangler.toml`).
- `src/sink.ts` — the #5690 agent-events sink (POST the queue
  broker's `/events-append` when `EVENTS_BROKER_URL` is set; the
  broker route is public since #6925 — see below — and the Worker's
  own INSERT into fleet-queue `events` remains as the outage
  fallback when the var is unset), plus the fleet-queue stores that
  replace PG `agent.repo_snapshots` (`agent_repo_snapshots`) and
  `agent.watermarks` (`agent_watermarks`, `dirty:<repo>` keys).
- `src/drain.ts` + `src/thresholds.ts` — the #15834 C2 drain age sweep
  run by the `*/5 * * * *` Worker cron trigger (design D4.2), setting
  `drain-due:<kind>` when a queued kind's oldest un-drained item
  reaches its configured age threshold.
- `src/mirror.ts` — the #8580 GitHub issue/PR/comment read-model
  mirror (`mirror.sql`).
- Admin sync-queue endpoints (`src/index.ts`, `src/sync_queue.ts`): both
  require `Authorization: Bearer <ADMIN_TOKEN>` and fail closed with
  `503 admin_token_not_configured` when `ADMIN_TOKEN` is unset or
  `401 unauthorized` on mismatch.
  - `GET /admin/sync-queue` — lists sync-queue items via
    `listSyncQueue(env)` (`{ok: true, items}`).
  - `POST /admin/repair` — accepts an optional JSON object body up to
    64 KiB (`413 payload_too_large`, `400 bad_json` /
    `invalid_json_object`) with optional `repos` (array of known
    `FLEET_REPOS` strings; `400 invalid_repos_list` / `unknown_repo`)
    and `reset_dead_letter` (boolean, defaults to `true`), enqueues a
    repair sweep via `enqueueRepairSweep`, and returns
    `{ok: true, enqueued}`.

## Broker route (#6925)

`EVENTS_BROKER_URL = https://queue-broker.security.cab`: a
Cloudflare Tunnel ingress row on the pm-stack tunnel
(`0ee3bf69-e5d1-4ed8-95de-4a17a18156b5`) forwarding to the
broker's tailnet listener (`100.99.113.103:4801`). A Cloudflare
Access application on the hostname admits only the
`github-ci-worker-queue-broker` service token; the Worker sends
its `CF-Access-Client-Id` / `CF-Access-Client-Secret` headers
plus the broker's own `X-Agent-Token` (the broker does not read
`Authorization: Bearer`). Auth chain, verified live 2026-11-07:
no Access headers → 403 at the edge; Access headers with a wrong
agent token → 401 from the broker; both correct → the broker
answers. Unsetting `EVENTS_BROKER_URL` reverts the sink to the
direct-Turso INSERT fallback with no code change.

## Writes (D1 via `D1GW` / libSQL — no Postgres anywhere)

- `workflow_run` → `ci_events` in **fleet-platform**,
  `INSERT OR IGNORE` on `dedupe_key`, `id` unset (dedupe_key is
  the identity; readers use `received_at`).
- Fleet-repo `push` → head_sha advance in `agent_repo_snapshots`
  (fleet-queue) + a `push` sink event.
- Fleet-repo `pull_request` / `issues` / `issue_comment` / `sub_issues` /
  `pull_request_review` / `pull_request_review_comment` / `check_run` /
  `status` → sink event + `dirty:<repo>` watermark in `agent_watermarks`
  (fleet-queue) + GitHub mirror upsert (`src/mirror.ts`; `#8580`, `#14170`,
  `#32402`).

## Secrets (names only; set with `wrangler secret put`)

`GITHUB_WEBHOOK_SECRET` (new value minted for this Worker, vaulted
in BWS as `cloudflare.github-ci-webhook-secret`; the org/App flip
rotates it again per #5693), `TURSO_PLATFORM_TOKEN`
(`turso.fleet-platform-rw-token`), `TURSO_QUEUE_TOKEN`
(`turso.fleet-queue-rw-token`), `EVENTS_BROKER_TOKEN` (the queue
broker's own agent token — the value in
`~/.config/queue-broker/token` on the laptop), and
`EVENTS_BROKER_ACCESS_CLIENT_ID` / `EVENTS_BROKER_ACCESS_CLIENT_SECRET`
(the #6925 Access service token, vaulted in BWS as
`cloudflare.access.queue-broker-client-id` /
`cloudflare.access.queue-broker-client-secret`).
Optional `ADMIN_TOKEN` enables bearer authentication for
`GET /admin/sync-queue` and `POST /admin/repair` (both fail closed
when unset).

## Run locally

```sh
npm ci
npm test        # vitest + @cloudflare/vitest-plugin
npm run dev     # local Worker preview
```

## Production release

Changes to `pkgs/github-ci/worker/` on `main` run
`.github/workflows/github-ci-worker-deploy.yml`. The release tests and
type-checks the Worker, uploads a version, stages it at 0% traffic, and
requests `/version` with a Cloudflare version override. Promotion to 100%
requires the answer to equal that merge commit; a failed gate leaves the
previous version serving. A successful release records its commit and
workflow in `pm-stack/platform/workers.json`. Newly deployed Workers
with no prior version use the explicit bootstrap path; this Worker used
the staged promotion path.

The first automatic release completed on 2026-12-02: run
[46862439118](https://github.com/developing-today/code/actions/runs/46862439118)
promoted version `14da5bba-5851-43c8-9174-882620661d87`; the public
`/version` route and `workers.json` both report commit
`29313e4e735199412d0eae18e1bb1eae4189c26d`.

For a deliberate rollback, use the `rollback` operation in
`.github/workflows/cf-worker-versions-release.yml` from `main`, supplying
the target Worker and full version UUID. There is no package-level direct
production deploy command; use `npm run dev` for local work.

The cutover from the earlier Postgres receiver is complete (#5693,
closeout below).

## Cutover closeout (2026-11-14, task 16806)

The flip is complete and the Edge Function is retired:

- **Dedupe diff clean.** Every `dedupe_key` in the Postgres
  `ci.events` ledger (11,203 keys) exists in Turso `ci_events`.
  The only gap was the Postgres ledger's final 4 rows
  (2026-11-06T17:47–18:00Z, received after the backfill watermark);
  those 4 rows were backfilled into Turso and the diff re-ran at
  zero missing. Turso held 27,648 rows at closeout, 16,445 of them
  written after the Postgres ledger stopped.
- **Postgres write-silence verified.** `ci.events` last write is
  2026-11-06T18:00:26Z — eight days of silence while the fleet
  produced ~16k Turso events. No sender still reaches the old
  receiver; every fleet repo's webhook points at this Worker
  (verified per repo: code, opencode, openchamber, darwin-nix).
- **Old receiver retired.** The previous receiver was deleted on
  2026-11-14, and its database project has since been deleted too;
  Turso is the only store. The Worker → Turso write path was
  verified live after the deletion (new `ci_events` rows within a
  minute). Rollback, if ever needed, is a redeploy of this Worker.

## Scheduled triggers (`wrangler.toml` `[triggers]`)

Both Worker cron triggers are declared in `wrangler.toml`, dispatched by
`scheduled()` in `src/index.ts`, and registered in
`doc/fleet-schedule-registry.md` (Surface 7):

- **`*/5 * * * *` (every 5 min UTC) — C2 drain age sweep (#15834):**
  calls `ageSweep` (`src/drain.ts`) against `src/thresholds.ts`,
  reading each C2 queued kind's oldest item past its `drain:<kind>`
  cursor in `fleet-queue` and setting `drain-due:<kind>` when it
  reaches its age threshold (design D4.2). Standing signals are never
  moved; the count leg fires on append in the same Worker.
- **`17 4 * * *` (daily 04:17 UTC) — `ci_events` 90-day retention prune (#6581, #5693):**
  deletes `ci_events` rows older than 90 days from `fleet-platform`
  through the Worker's `TURSO_PLATFORM_*` / `D1GW` binding; idempotent
  on repeat runs.

## Retention (90 days hot)

`ci_events` keeps 90 days hot in `fleet-platform`, per the #5693 design.
The Worker's daily `17 4 * * *` cron (above) prunes rows older than 90
days. The manual `scripts/prune-ci-events.py` remains available for an
operator-run dry-run or repair:

```sh
python3 scripts/prune-ci-events.py            # delete past 90 days
python3 scripts/prune-ci-events.py --dry-run  # count only
```

The script resolves the Turso token by name (`turso.fleet-platform-rw-token`);
`--dry-run` prints counts without deleting. The Worker uses its existing
`TURSO_PLATFORM_*` binding through the D1 gateway; its daily prune is
idempotent.

## GitHub mirror (#8580)

Fleet-repo `issues` / `pull_request` / `issue_comment` / `sub_issues` /
`pull_request_review` / `pull_request_review_comment` / `check_run` /
`status` deliveries also upsert the GitHub mirror in **fleet-queue**
(`src/mirror.ts`; DDL in `mirror.sql`): `github_mirror_issues` (title,
body hash, state, labels, assignees, comments count, latest agent-note
pointer), `github_mirror_pull_requests` (+ merged, draft, head/base),
`github_mirror_pr_comments` (issue and inline review comments; bodies
stored as `NULL` for non-public repos, `#32402`, `#32234`),
`github_mirror_pr_reviews` (review states, bodies, and commit IDs),
`github_mirror_check_summaries` (head-SHA-bound `check_run` / `status`
summaries; Actions logs and artifacts are never stored), and
`github_mirror_meta` (per-repo staleness: `last_webhook_at` /
`last_webhook_event` stamped here; `last_backfill_at` stamped by the
backfill/repair sweep).

The mirror is a **read model**: rebuildable from GitHub at any time,
never a second truth. Staleness is reported, never gated on (#8575).
Mirror write failures are fatal (500 -> GitHub retries), matching the
ci_events policy.

### Backfill / repair sweep

`scripts/backfill.ts` reconciles the mirror from the GitHub API —
the repair path for anything the webhooks missed (a Worker outage,
a repo whose hook was added late, a deletion, which GitHub never
replays). It diffs every issue/PR in a repo against the stored rows
on `(gh_updated_at, body_hash)`, re-upserts changed rows through the
same statement builders the webhook paths use (all guards apply
identically), tombstones + deletes stored numbers the API no longer
returns, re-derives the latest-agent-note pointer for changed items
from their surviving comments, and stamps
`github_mirror_meta.last_backfill_at`. It never stamps the webhook
fields. Run it from this directory:

```sh
GH_TOKEN=$(gh auth token) \
TURSO_QUEUE_TOKEN=$(fleet secrets get turso.fleet-queue-rw-token) \
npm run backfill -- [owner/repo ...]   # default: every FLEET_REPOS repo
```

Output is one JSON summary line per repo (seen / upserted /
vanished_deleted / pointers_set / pointers_cleared / unchanged).

## Scheduled CI

The Worker's vitest suite runs in GitHub Actions via
`.github/workflows/github-ci-worker-tests.yml` (inventoried in
`doc/fleet-schedule-registry.md` Surface 4) daily at 07:17 UTC
(`17 7 * * *`) and on `workflow_dispatch` with a 10-minute timeout
(main tier, no `push` or `pull_request` triggers). It asserts
`package.json`, `package-lock.json`, and all four suite files under
`pkgs/github-ci/worker/test/` (`policy.test.ts`, `turso.test.ts`,
`sink.test.ts`, `worker.test.ts`) exist, then runs `npm ci` and
`npm test` on Node 24.

Update `doc/fleet-schedule-registry.md` (Surface 4) in the same pass
whenever this schedule or entrypoint changes.

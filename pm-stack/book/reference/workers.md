# The workers

## Worker registry on 2026-12-24

The [platform registry](https://github.com/developing-today/code/blob/a834388f68c5d6ee829a9eebf7d6c96a4066fe8c/pm-stack/platform/workers.json) (`pm-stack/platform/workers.json`) now lists **35 Workers** (up from 33 on 2026-12-24 after registering `pm-search-door` and `id-nav`). It marks 33 in service, with 29 released through GitHub Actions and four released manually. The other two are undeployed prototypes. These are recorded release paths and states. Check the service itself for availability.

Use the source directory to find the configuration and entry point for each Worker. The two ID interfaces share one directory but have separate configurations. The mail and Bedside & Away builds generate their deployment manifests. The [registry check](https://github.com/developing-today/code/blob/c3c4418a856c801c77f64d586466cfcd57f8702c/pm-stack/platform/workers.test.ts) accounts for both generators, ignores the uninstantiated room template and counts the console bootstrap configuration under the same name as the console.

| Worker                     | Source directory                      | Release    | Purpose and dependencies                                                                                                                                                          |
| -------------------------- | ------------------------------------- | ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pm-console-edge`          | `pm-stack/console/edge`               | Actions    | Serves the PM console and queues actions for replay when the host is unavailable.                                                                                                 |
| `pm-service`               | `pm-stack/pm-service`                 | Actions    | Serves the hosted dashboard and read API behind the console edge. D1 resolves the account, browser session and tenant projections.                                                |
| `pm-search-door`           | `pkgs/pm-search/worker`               | Actions    | Unified PM search door (`pm-search-door-deploy.yml`) querying Atlas, Atlas Ledger snapshots, Drive via `drive-door`, and GitHub; refreshes Drive listings in KV every 10 minutes. |
| `pm-dispatch-hosted`       | `pm-stack/dispatch-hosted`            | Actions    | Reads dispatch jobs through the D1 gateway, records driver leases and cycles, and schedules a wake-up every 15 minutes.                                                           |
| `message-bridge`           | `pkgs/message-bridge/worker`          | Actions    | Accepts messages from the connectors and exposes their delivery history. See the Fleet book’s `concepts/bridge.md`.                                                               |
| `decision-events`          | `pm-stack/decision-events-worker`     | Actions    | Receives decision activity and streams changes to subscribers by decision set.                                                                                                    |
| `pm-notify`                | `pm-stack/notify-relay`               | Actions    | Monitors aggregator heartbeats, sends Web Push on silence and recovery, and accepts producer notifications at `POST /notify`.                                                     |
| `mcpx`                     | `pkgs/mcpx/worker`                    | Actions    | Checks OAuth access before forwarding MCP calls to the laptop bridge. See the MCPX book’s `worker.md`.                                                                            |
| `github-ci`                | `pkgs/github-ci/worker`               | Actions    | Receives GitHub webhooks and persists CI events through the database gateway.                                                                                                     |
| `voice-line`               | `pm-stack/voice-line-worker`          | Actions    | Handles push-to-talk over a WebSocket and records calls in D1 through VoiceLineGateway.                                                                                           |
| `muse-agent-handoff`       | `scripts/muse/handoff/worker`         | Actions    | Delivers encrypted credentials to a new lane once, within a 15-minute window.                                                                                                     |
| `desktop-commander`        | `pkgs/desktop-commander/worker`       | Actions    | Relays remote MCP requests to Desktop Commander. See the Fleet book’s `concepts/commander.md`.                                                                                    |
| `fleet-hosted`             | `pkgs/fleet/hosted-worker`            | Actions    | Routes authenticated fleet queries, queue operations, ingestion and sync. See the Fleet book’s `concepts/fleet-hosted.md`.                                                        |
| `fleet-conductor-hosted`   | `pkgs/fleet/conductor-hosted`         | Actions    | Reports conductor health and version, exposes the authenticated driver lease from D1 and runs a scheduled heartbeat.                                                              |
| `agent-inbox`              | `pm-stack/agent-inbox/worker`         | Manual     | Receives agent email, archives messages in R2 and indexes extracted links and codes in Turso for authenticated retrieval.                                                         |
| `webhook-gateway`          | `pm-stack/webhook-gateway`            | Manual     | Verifies GitHub signatures, archives payloads in R2, appends delivery records via `ledger-svc` and retries delivery through a queue and scheduled sweeper.                        |
| `webhook-gateway-sink`     | `pm-stack/webhook-gateway/sink`       | Manual     | Receives deliveries through the gateway’s `SINK` binding and records them in KV while the downstream target is being connected.                                                   |
| `ledger-svc`               | `pm-stack/webhook-gateway/ledger-svc` | Manual     | Appends webhook deliveries to D1 over an internal service binding. It exposes no public HTTP handler.                                                                             |
| `drive-door`               | `pkgs/fleet/drive-door`               | Actions    | Lists folders and file metadata and streams file bytes from the configured Google Drive exchange folders.                                                                         |
| `atlas-search`             | `pkgs/atlas-search/worker`            | Actions    | Runs queries against the Atlas databases and tracks each query in a Durable Object. See the Atlas book’s `reference/worker-api.md`.                                               |
| `d1-gateway`               | `pkgs/d1-gateway/worker`              | Actions    | Translates requests from Turso-compatible clients into D1 operations. Check the target database before classifying a client as a Turso reader.                                    |
| `cold-store-rehydrator`    | `pkgs/cold-store-reaper/worker`       | Actions    | Finds an object by hash in a Drive bundle, verifies it and returns the contents.                                                                                                  |
| `developing-today-backup`  | `infra/github-backup/worker`          | Actions    | Receives GitHub changes and signals the backup mirrors to refresh.                                                                                                                |
| `fleet-git-rehost`         | `infra/github-backup/rehost/worker`   | Actions    | Serves read-only Git clones from R2 when the usual origin and backup host are inaccessible.                                                                                       |
| `pkarr`                    | `pkgs/pkarr-worker`                   | Actions    | Publishes and resolves signed identity records over HTTP and DNS-over-HTTPS.                                                                                                      |
| `id-hosted-worker`         | `pkgs/id/hosted-worker`               | Actions    | Stores tenant data in D1, blobs in R2 and state in Durable Objects. The object endpoint fails closed until authentication is configured.                                          |
| `id-nav`                   | `pkgs/id/nav-worker`                  | Actions    | Hosted executor for the `id.nav` grant surface (#32882); answers `POST /v1/nav` from the `id-nav-snapshots` R2 bucket (`current.json`) via `id-nav-auto-release.yml`.             |
| `id-mail`                  | `nixos/services/id-mail/worker`       | Actions    | Sends confirmation and sign-in codes by POST. The generated Cloudflare script name is `mail`. See the ID book’s `reference/mail-worker.md`.                                       |
| `id-worker-poc`            | `pkgs/id/worker-poc`                  | Undeployed | Demonstrates a native ID world running inside a Worker. See the ID book’s `reference/worker-poc.md`.                                                                              |
| `id-d1-journal-poc`        | `pkgs/id/worker-poc/d1-journal-poc`   | Undeployed | Demonstrates persisting the ID journal in D1. See the ID book’s `reference/d1-journal-poc.md`.                                                                                    |
| `id-explorer`              | `pkgs/id-explorer`                    | Actions    | Hosts the ID web interface in a Cloudflare Container. Its release uses `wrangler.jsonc`.                                                                                          |
| `id-launchpad`             | `pkgs/id-explorer`                    | Actions    | Serves community apps with separate assets, graph storage and a Durable Object. Its release uses `wrangler.launchpad.jsonc`.                                                      |
| `lab-ops-hub`              | `pkgs/lab-ops-hub`                    | Actions    | Exercises Workers services within the plan’s included allowances.                                                                                                                 |
| `cf-container-hello`       | `pkgs/cf-container-hello`             | Actions    | Runs a small example container to diagnose startup failures in the lab hub.                                                                                                       |
| `bedside-and-away-backend` | `pkgs/bedside-and-away`               | Actions    | Serves signed API requests using Turso and a gateway origin. The build generates the manifest with `external/cf-build.mjs`.                                                       |

## Unified search Worker (`pm-search-door`)

The [unified search Worker](https://github.com/developing-today/code/blob/c3c4418a856c801c77f64d586466cfcd57f8702c/pkgs/pm-search/worker/wrangler.toml) declares `pm-search-door` in `pkgs/pm-search/worker`. On 2026-12-24 it sat outside the registry; `pm-stack/platform/workers.json` now registers it as `in service`, deployed via GitHub Actions (`pm-search-door-deploy.yml`) at `https://pm-search-door.developing-today.workers.dev`.

`POST /search` queries the configured sources. Service bindings connect it to `drive-door` and `atlas-search`. A scheduled refresh updates the Drive listings in KV every ten minutes. Without caller authentication configured, the service returns HTTP 503. This is a separate service from the dashboard’s `/search` page.

## Count reconciliation (D6, D17, D41)

The November 23, 2026 survey counted 22 rows. Adding `cold-store-rehydrator` and `developing-today-backup` brought the historical ledger to 24 rows. Of these, 21 represented Workers. The other three described the exec tunnel, the laptop aggregator and a duplicate dashboard entry. The console took over the retired `queue-transport-alert` probe on 2026-11-27 (#16242).

The detailed entries and cross-book references below retain that survey’s scope. The dated registry above tracks later additions. For database changes since the survey, see [Data stores: the Turso estate](data-stores.md).

## `decision-events`

- **What it is:** The PM stack decision-events Worker (`pm-stack/decision-events-worker/wrangler.toml`). `platform/workers.json` records its state as "in service", deployed from GitHub Actions (`decision-events-worker-deploy.yml`).
- **Inputs and shape:** Routes are `POST /events` (alias `/webhook`), `GET /sets?limit=`, `GET /sets/&lt;setId&gt;/events`, `GET /sets/&lt;setId&gt;/state`, `PUT /sets/&lt;setId&gt;/definitions`, `GET /sets/&lt;setId&gt;/definitions`, `POST /sets/&lt;setId&gt;/answers` (#13491), `GET /sets/&lt;setId&gt;/stream`, and `GET /health`. Authentication is a shared secret (except `GET /health`).
- **Behaviour:** Decision-set activity events land in three places: `fleet-platform` via `d1-gateway` (table `decision_set_events`, defaulting to `FLEET_PLATFORM_D1_URL` over the libSQL/Hrana HTTP pipeline with `FLEET_PLATFORM_URL` or `DECISION_EVENTS_TURSO_URL` override for Turso rollback), the Worker's own D1 database (`schema.sql`), and a per-set Durable Object (`DecisionSetEvents`) that fans out live to WebSocket subscribers. The producer is the aggregator's `scripts/sync-decision-events.ts`, which drains the decision-event outbox to `fleet-platform` (via `d1-gateway` by default) and to this Worker.
- **Failure shapes:** Fail-closed with no secret configured.

## `voice-line`

- **What it is:** The voice Worker (`pm-stack/voice-line-worker/wrangler.toml`) uses VoiceLineGateway to reach the D1 `voice-line-ledger`. The former Turso database was retired under #16852.
- **Inputs and shape:** Push-to-talk runs over a WebSocket in a Durable Object. Speech-to-text and text-to-speech are Workers AI calls.
- **Behaviour:** The original survey recorded template-based answers from intent and a queue snapshot. See [Model dependencies](models.md) for the speech models.
- **Failure shapes:** None recorded in the survey.

## `pm-notify`

- **What it is:** The notify relay Worker (`pm-stack/notify-relay/wrangler.toml`, worker name `pm-notify`): the dead-man's switch for the push system.
- **Inputs and shape:** The aggregator posts a heartbeat of about 60 seconds (`NOTIFY_RELAY_HEARTBEAT_MS`) and mirrors push subscriptions to the relay. A singleton Durable Object re-arms an alarm at last-beat + 150 seconds.
- **Behaviour:** On silence the relay sends exactly one `stack.silent` Web Push; on recovery, exactly one recovered push. The `stack.silent` pushes ride the `incident` preference class.
- **Deployment state (D5, resolved):** Deployed 2026-11-26 (CF-10, #14950) and since moved to GitHub Actions (`pm-notify-deploy.yml`). `platform/workers.json` records `pm-notify` as "in service", deployed from Actions (`deploy: "actions"`), at `https://pm-notify.developing-today.workers.dev`, with `GET /status` and heartbeat/mirror live. The event-mirror route (`POST /mirror/subscriptions`) and the edge answer-intake routes (`GET /answer/<ledgerId>`, `POST /api/needs-drew|needs-user/<ledgerId>/answer`, `GET /answers`, `POST /answers/ack`) are routed — the `notify-relay/src/index.ts` header lists them in the closed route list. What remains is the laptop side: `PM_AGG_NOTIFY_RELAY_URL` wiring and the real-device dead-man's-switch drill (#14950). Until the laptop wiring lands, the aggregator side sends no heartbeats and phone answers still go to the laptop aggregator.

## `pm-console-edge`

- **What it is:** The PM console edge Worker (`pm-stack/console/edge/wrangler.jsonc`, plus `edge/init/wrangler.jsonc`). Deployed from Actions as `pm-console-edge` per `platform/workers.json`.
- **Inputs and shape:** Sources are `console/edge/src/worker.ts`, `entry.ts`, `edge.ts`, and `direct.ts`. The route is attached by the host's `scripts/expose.py` after a health check.
- **Behaviour:** It serves the same console SPA and API at `pm.security.cab` when the laptop is away: actions are held by the edge and replayed through the console's audited action table when the host returns. `direct.ts` is the direct-to-host implementation; `edge.ts` is the held-action implementation.
- **Health contract (PR #16170):** `GET /console/health` is unauthenticated and reports `{version, deployedAt, ageSeconds, host}` plus the state body (`console/edge/src/entry.ts`). `version` is the full deployed commit id stamped as the `VERSION` var; `deployedAt` is the `DEPLOYED_AT` var stamped at deploy, normalised to ISO; `ageSeconds` counts seconds since deploy. Missing or future stamps report `deployedAt: null` and `ageSeconds: null` — never invented. The release gate and deploy workflow require the exact SHA with a fresh age. This is the edge Worker's health surface; the laptop console server's `GET /console/health` (`console/src/server.ts`) still returns `{ok:true}` and is documented under Console server routes.
- **M1 front-door routes:** `/health` is a fixed hosted surface and appears in `routes` as `hosted`. `/pages`, the `/projects` redirect, and canonical-host HTML 404 each have a durable route state; an explicit tunnel flip serves that path through the laptop host, and a failed hosted read falls to the host while recording `degraded` and `fellAt`. A later hosted success clears the fall. Writes do not use this fallback.
- **M1 release flip:** this workflow's production job runs only for `main`. After the workers.dev health answer matches the release SHA, Actions sends a GitHub OIDC token to the machine-only `/internal/deploy-route-flip` path on workers.dev. The edge verifies the repository, main ref, workflow, audience, token lifetime, and exact deployed SHA before persisting all three route entries together. A failed health gate restores the previous Worker version; the canonical hostname and unauthenticated requests cannot invoke the route-flip endpoint.
- **Failure shapes:** UNVERIFIED: the exact edge-only route table, beyond the roles of `edge.ts` and `direct.ts` recorded in the survey.

## `pkarr`

- **What it is:** The Pkarr relay Worker (`pkgs/pkarr-worker/wrangler.jsonc`).
- **Inputs and shape:** A `PkarrStore` Durable Object, rate limiters, and DNS-over-HTTPS.
- **Behaviour:** The relay stores and serves Pkarr records under its rate limits.
- **Failure shapes:** None recorded in the survey.

## `lab-ops-hub`

- **What it is:** The lab ops hub Worker (`pkgs/lab-ops-hub/wrangler.jsonc`).
- **Inputs and shape:** Two Durable Objects, `LiveRoom` and `CrawlerContainerV2` (migration `v2`, superseding `CrawlerContainer`); a D1 database, `labops-db`; an R2 bucket, `labops-files`; a KV namespace, `CACHE`; a queue, `labops-jobs`; Workers AI (`AI`); Workers Assets (`public/`); and a daily cron (`23 4 * * *`, #17373).
- **Behaviour:** The hub combines live-room state and a crawler container behind one Worker.
- **Failure shapes:** None recorded in the survey.

## `cf-container-hello`

- **What it is:** The Cloudflare Containers hello and probe Worker (`pkgs/cf-container-hello/wrangler.jsonc`).
- **Inputs and shape:** Three container classes (Durable Objects): `HelloContainer`, `CrawlerProbe`, and `HelloLite` (migration `v2`, `instance_type: "lite"`, binding `HELLO_LITE`).
- **Behaviour:** A hello and probe surface for Cloudflare Containers: it exists to exercise the container platform, not to serve product traffic.
- **Failure shapes:** Container-forwarding routes (`/`, `/name/<name>`, `/lite`, `/probe`) fail closed with `503` when `API_TOKEN` is unset and `401` on missing or invalid auth (#955); `/worker-marker` and `/version` remain public.

## `muse-agent-handoff`

- **What it is:** The agent handoff Worker (`scripts/muse/handoff/worker/wrangler.jsonc`).
- **Inputs and shape:** A `Handoff` Durable Object holds handoff state.
- **Behaviour:** Agent handoffs pass through this Worker's Durable Object.
- **Failure shapes:** None recorded in the survey.

## `github-ci`

- **What it is:** The GitHub webhook receiver for fleet CI events. Its configuration is `pkgs/github-ci/worker/wrangler.toml`.
- **Inputs:** GitHub webhook deliveries from fleet repositories.
- **Behaviour:** The December 23 migration record places `ci_events` in D1 `fleet-platform` behind the gateway (#13844, #13504).
- **Failure shapes:** None recorded in the survey.

## Exec door (security.cab) — not a Worker

- **What it is:** A path-scoped Cloudflare Tunnel ingress hostname, `exec.security.cab`, fronting the laptop's fleet queue broker — the public rendezvous for `fleet actions exec` (#13774), where GitHub Actions runner agents dial out and register with the broker. It is the third security.cab door alongside the commander and mcpx doors (#13404, #13657, #13774 family), but unlike those two it has no Worker in its path at all.
- **Inputs and shape:** The remotely managed sandbox-link tunnel carries an ingress rule for paths matching `^/actions-exec-(register|poll|io|result|close)$` on `exec.security.cab`, forwarded to the queue broker at `100.99.113.103:4801`. In code the door is a broker URL, not a Worker: `pkgs/fleet/crates/fleet/src/actions.rs` sets `DEFAULT_BROKER_URL` to `https://exec.security.cab`.
- **Behaviour:** There is no Access app in front, by design: the runner job's GitHub OIDC token is the authentication, verified at the broker. Path scoping is enforced at the tunnel — a tokenless `POST /actions-exec-poll` returns the broker's own 401, and other paths on the host return 404 (verified from outside in the #13774 Slice 5 deploy record).
- **Evidence verdict (D18):** NOT-A-WORKER (survey `survey/worker-evidence.md` §1). No wrangler config exists for it anywhere in the repo, and none could: the tunnel is remotely managed, so its ingress lives in Cloudflare, not in the repository. It leaves the worker census; its documentation stays in this book as a tunnel door.

## The pm-aggregator — not a Worker

- **What it is:** The PM dashboard application itself: a Bun/TypeScript server on the laptop (`pm-aggregator-ui`), a read-mostly projection over the projector and link registry, Kaneo, Pad and Grist, with the alert and push engine inside it. The #13844 Turso audit names it as a Cloudflare Worker writing `fleet-platform` through the Turso HTTP API; the audit got the runtime wrong — it runs on the laptop, not in a Worker — and since the December migration `fleet-platform` defaults to Cloudflare D1 via `d1-gateway` over the libSQL/Hrana HTTP pipeline (`FLEET_PLATFORM_D1_URL` in `pm-stack/aggregator/src/decision-events-sync.ts`, with `FLEET_PLATFORM_URL` override for Turso rollback).
- **Where it runs:** Laptop host `amd`, as the systemd user service `pm-aggregator` (NixOS-packaged from `pkgs/pm-aggregator`), listening on port 4870 (loopback and tailnet) with the freshness IPC listener on 4871. It has no public route of its own; its public face is the console and edge surface.
- **Evidence verdict (D18):** NOT-A-WORKER (survey `survey/worker-evidence.md` §2). `pm-stack/aggregator/` contains no wrangler config, and `pm-stack/platform/workers.json` lists no aggregator entry. The application is covered in [The aggregator website, page by page](website-pages.md) and [The aggregator: one state, many sources](../concepts/aggregator.md).
- **Failure shapes:** None recorded in the survey.

## The dashboard row — a duplicate, not a Worker

- **What it is:** Not a separate thing at all. "The dashboard" is the aggregator's other name — the same laptop service as the entry above. The #13844 audit split one laptop application into two Workers that do not exist: its owner list names the aggregator and the dashboard separately, and its §G2 names a "dashboard Worker" reading the ingest families.
- **Evidence:** `pm-stack/aggregator/README.md` line 3 calls the aggregator UI "the dashboard Drew lives in"; `pm-stack/PORTS.md` names the single 4870 row "pm-aggregator (dashboard HTTP)" — one row, one service, both names; the console's own header states "The dashboard (pm-aggregator) shows the fleet; this service acts on it", and its `dashboardUrl` defaults to `http://127.0.0.1:4870`.
- **Evidence verdict (D18):** The original dashboard entry duplicated the laptop aggregator. The registry distinguishes `pm-console-edge` from the hosted `pm-service` that supplies the dashboard and read API.

## `cold-store-rehydrator`

- **What it is:** The cold store rehydrator Worker (`pkgs/cold-store-reaper/worker/wrangler.toml`): the read path of the Google Drive cold store. `platform/workers.json` (group "data") records its state as "in service", deployed from GitHub Actions (`cf-worker-versions-release.yml`), at `https://cold-store-rehydrator.developing-today.workers.dev`.
- **Inputs and shape:** Routes are `GET /health` (no auth) and `GET /fetch/<sha256>` (Bearer `REHYDRATOR_API_KEY`). Bindings are a D1 database, `cold-store-manifest` (binding `MANIFEST`), and a `BundleFlight` Durable Object that single-flights work per bundle. Secrets are set by the deploy app from Bitwarden by name: `REHYDRATOR_API_KEY`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, and `GOOGLE_REFRESH_TOKEN` — the same Google grant the Python reaper in the same package uses.
- **Behaviour:** Given an object's sha256, the Worker looks the object up in the D1 manifest (objects → members → bundles), and the `BundleFlight` object pulls exactly that member's zstd frame out of its Drive bundle by byte range, decompresses it, verifies the sha256, and returns the original bytes. Successful fetches carry `X-Cold-Store-Sha256` and `X-Cold-Store-Bundle` headers. The manifest is kept current by the reaper's `cold-store sync-manifest`; the v1 slice serves the object on the same request — filling R2 first and flipping the manifest state back to `hot` belong to the caller's layer.
- **Failure shapes:** `401` without the API key; `404` for an unknown sha (and for every sha until `sync-manifest` has run against a manifest containing verified bundles); `502` on any Drive, decode, or hash failure — bytes are never returned unverified, so a sha256 mismatch after decompression is a 502, not a best-effort serve.

## `developing-today-backup`

- **What it is:** The GitHub backup webhook Worker (`infra/github-backup/worker/wrangler.toml`): the webhook half of the GitHub estate mirror system. `platform/workers.json` (group "data") records its state as "in service", released from GitHub Actions (`developing-today-backup-deploy.yml`), at `https://developing-today-backup.developing-today.workers.dev`. Main pushes use the shared staged exact-SHA gate; manual rollback uses `cf-worker-versions-release.yml`. The rest of the system — the mirror scripts in `infra/github-backup/bin/` — is not a Worker: it runs on the laptop under systemd user timers (`nixos/home/github-backup.nix`).
- **Inputs and shape:** Routes are `POST /github` (GitHub webhook), `GET /queue` and `POST /queue/ack` (both Bearer-authenticated for the laptop drainer), `GET /health`, and unauthenticated `GET /version` (deployed commit). Its one binding is a KV namespace, `GHB_EVENTS`, holding the queued webhook events with a seven-day TTL. Secrets `GITHUB_WEBHOOK_SECRET` (the same value as on the `developing-today-backup` GitHub App) and `DRAIN_BEARER` are uploaded from repository Actions secrets by name.
- **Behaviour:** The GitHub App (`developing-today-backup`, metadata and contents read, push and repository events) sends webhooks to this Worker; the Worker verifies the `X-Hub-Signature-256` HMAC and queues `{id, repo, event, action, ts}` in KV. The laptop drains the queue every five minutes and fetches just those mirrors (per-repo coalescing fifteen minutes), acking an event only when its fetch landed. Events are a freshness signal only: every mirror is also fetched daily regardless, and a weekly reconciliation sweep re-inventories GitHub against the mirror tree — webhooks may be missed; the sweep may not.
- **Failure shapes:** Fail-closed with no webhook secret configured (500, #6951); `401` on a bad webhook signature or a missing drain bearer; a webhook payload with no repository is answered 202 and queues nothing; a declared or streamed webhook body over 25 MB is refused (413) before it is buffered.

## Cross-book references from the original survey

| Worker                  | Covering book and chapter (per the ledger)                                                                                                                                                                                                                                                                                           |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `atlas-search`          | Atlas book — `concepts/service-and-worker.md`, `reference/worker-api.md`, `operations/services.md`. Covered. Published at [https://developing-today.github.io/code/atlas/](https://developing-today.github.io/code/atlas/)                                                                                                           |
| `message-bridge`        | Fleet book — `concepts/bridge.md`, `reference/bridge.md` (concept and CLI covered; Worker deployment detail is the fleet sideline extension). Covered. Published at [https://developing-today.github.io/code/fleet/](https://developing-today.github.io/code/fleet/)                                                                 |
| `id-hosted-worker`      | ID book — `concepts/hosted.md`, `reference/hosted-worker.md`. Covered.                                                                                                                                                                                                                                                               |
| `desktop-commander`     | Fleet book — `concepts/commander.md` (The Commander door: Desktop Commander over MCP), landed in this programme (PR #13915). Covered. Published at [https://developing-today.github.io/code/fleet/](https://developing-today.github.io/code/fleet/)                                                                                  |
| `mcpx`                  | mcpx book — `worker.md` (The door Worker at mcpx.security.cab), landed in this programme (PR #13906). Covered.                                                                                                                                                                                                                       |
| `fleet-hosted`          | Fleet book — `concepts/fleet-hosted.md` (The hosted edition: fleet-hosted), landed in this programme (lane FLEET-SIDELINE-2, PR #13978). Covered.                                                                                                                                                                                    |
| `queue-transport-alert` | Fleet book — `concepts/queue-transport-alert.md` (The queue watchdog: queue-transport-alert), landed in this programme (lane FLEET-SIDELINE-2, PR #13978). Covered. Retired 2026-11-27 (#16242): the Worker is removed and the PM console edge does the probe itself (#13503 slice 2); the concept page stands as the design record. |
| `mail` (id-mail worker) | ID book — `reference/mail-worker.md` (The mail Worker API), landed in this programme (PR #13914). Covered.                                                                                                                                                                                                                           |
| `id-worker-poc`         | ID book — `reference/worker-poc.md` (id-worker-poc: the World Durable Object proof of concept), landed in this programme (PR #13914). Covered.                                                                                                                                                                                       |
| `id-d1-journal-poc`     | ID book — `reference/d1-journal-poc.md` (id-d1-journal-poc: the D1 journal proof of concept), landed in this programme (PR #13914). Covered.                                                                                                                                                                                         |

Sources: PM-CENSUS coverage ledger Table A (wrangler configs and `.github/workflows/` on the laptop clone, HEAD `4d937b36409`), PM-SURVEY survey files `apps.md` (§10, §11, §13, §14), `push.md`, `website-pages.md`, and `disagreements.md` (D5, D6); survey `missed-workers.md` (the two D17 entries and the set comparison) and survey `worker-evidence.md` (the three non-worker verdicts, D18), census date 2026-11-23.

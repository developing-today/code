# Cloudflare Workers Migration Inventory & Baseline Audit

Date: `2026-12-19T15:30:00Z` · Repo HEAD: `89c26ffd39` · Refs: `#25896`, `#25899`, `#28193`, `#28194`, `#28195`, `#28196`, `#28197`

Machine-readable source of truth: [`deploy/workers-migration-matrix.json`](../deploy/workers-migration-matrix.json) (verified by [`deploy/test_workers_matrix.py`](../deploy/test_workers_matrix.py)).

## Summary Counts

| Category                                                          | Count | Notes                                                                                                                                                                                 |
| ----------------------------------------------------------------- | ----: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Total matrix entries (`units[]`)                                  |    38 | Deterministic sorted order by `unit_id`                                                                                                                                               |
| `deploy/units.json` `kind: "worker"`                              |    26 | 11 family (a), 13 family (b), 2 family (c)                                                                                                                                            |
| `deploy/units.json` `kind: "record-only"`                         |     3 | `agent-inbox`, `webhook-gateway`, `webhook-gateway-sink`                                                                                                                              |
| Excluded / not-deployed wrangler/cf configs                       |     6 | Covered in `d-external` (`none-excluded`)                                                                                                                                             |
| Census live-only Workers (no in-repo source)                      |     3 | `fleet-gh-cache`, `ledger-svc`, `queue-transport-alert`                                                                                                                               |
| Companion non-standalone wrangler configs                         |     5 | Tracked in `companion_configs[]` (zero uncovered `git ls-files '*wrangler*'`)                                                                                                         |
| Baseline missing (`lastDeployedCommit` null/omitted/unregistered) |     8 | 6 registered (`drive-door`, `decision-events`, `id-launchpad-worker`, `muse-agent-handoff`, `pm-console-edge`, `voice-line`) + 2 unregistered (`bedside-and-away-backend`, `id-mail`) |
| Promote-before-health workflows today                             |     4 | `pm-dispatch-hosted`, `pm-service`, `pm-console-edge`, `decision-events` (`deploy.yml`)                                                                                               |
| Distinct referenced secret **names** (zero values)                |    30 | `UPPER_SNAKE_CASE` names only; verified by test                                                                                                                                       |

## Key Factual Corrections vs Issue / Survey Text

1. **`d1-gateway` already stages at 0% before promotion.** Contrary to `#28194` ("d1-gateway promotes before health"), `pkgs/d1-gateway/worker/deploy.sh` now calls `.github/scripts/cf-worker-version-release.sh` with `--health-url https://d1-gateway.developing-today.workers.dev/version` before promoting.
2. **`pm-dispatch-hosted` promotes before health inside the shared workflow.** `.github/workflows/cf-worker-versions-release.yml` lines 395–420 branch around `cf-worker-version-release.sh`, uploading a version and deploying at 100% before checking `/health` (restoring previous on failure).
3. **`github-ci` is wrapper-classified but does not `workflow_call` the shared workflow.** `.github/workflows/github-ci-worker-deploy.yml` invokes `.github/scripts/cf-worker-version-release.sh` and `.github/scripts/record-worker-deploy.sh` directly.
4. **Push-only wrappers (no `workflow_dispatch`):** `cf-container-hello-deploy.yml`, `cold-store-rehydrator-deploy.yml`, `drive-door-deploy.yml`, and `fleet-conductor-hosted-deploy.yml`.
5. **`pm-console-edge` health path discrepancy:** `deploy/units.json` lists `https://pm.security.cab/version`, while `pm-stack/console/edge/src/entry.ts` and both deploy workflows serve/probe `/console/health` (and `/health`) returning `{version, deployedAt, ageSeconds}`.
6. **Non-`wrangler.*` live configs:** `id-mail` uses `nixos/services/id-mail/worker/cloudflare.config.ts` (`cf/config`), and `bedside-and-away-backend` generates its manifest via `pkgs/bedside-and-away/external/cf-build.mjs`.
7. **False-positive token avoided:** `atlas-search-worker-deploy.yml` contains `mktemp -d "$RUNNER_TEMP/atlas-search-secrets.XXXXXX"`, excluded from `secrets_referenced`.

---

## Family (a) — Shared-Wrapper Workers (`#28193`, 11 units)

All 11 use the Cloudflare Versions API via `.github/workflows/cf-worker-versions-release.yml` (10) or `.github/scripts/cf-worker-version-release.sh` directly (`github-ci`).

| `unit_id`                 | Config Path                                        | Primary Workflow (+ secondary)                            | Triggers                               | Versions API | Promote Before Health | Baseline SHA | Secret Names Referenced                                                                                                             |
| ------------------------- | -------------------------------------------------- | --------------------------------------------------------- | -------------------------------------- | :----------: | :-------------------: | ------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| `cf-container-hello`      | `pkgs/cf-container-hello/wrangler.jsonc`           | `.github/workflows/cf-container-hello-deploy.yml` (+1)    | push:main, schedule, workflow_dispatch |     yes      |          no           | `306408f8e3` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `cold-store-rehydrator`   | `pkgs/cold-store-reaper/worker/wrangler.toml`      | `.github/workflows/cold-store-rehydrator-deploy.yml` (+3) | push:main, workflow_dispatch           |     yes      |          no           | `38b1341b02` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`, `COLD_STORE_REHYDRATOR_CF_API_TOKEN`, `COLD_STORE_REHYDRATOR_STAGING_CF_API_TOKEN` |
| `developing-today-backup` | `infra/github-backup/worker/wrangler.toml`         | `.github/workflows/developing-today-backup-deploy.yml`    | push:main, workflow_dispatch           |     yes      |          no           | `d41137c2d6` | `BACKUP_WEBHOOK_SECRET`, `BACKUP_WORKER_BEARER`, `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                    |
| `drive-door`              | `pkgs/fleet/drive-door/wrangler.toml`              | `.github/workflows/drive-door-deploy.yml`                 | push:main                              |     yes      |          no           | `null`       | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `fleet-conductor-hosted`  | `pkgs/fleet/conductor-hosted/wrangler.toml`        | `.github/workflows/fleet-conductor-hosted-deploy.yml`     | push:main                              |     yes      |          no           | `aa92654245` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `fleet-git-rehost`        | `infra/github-backup/rehost/worker/wrangler.jsonc` | `.github/workflows/fleet-git-rehost-deploy.yml`           | push:main, workflow_dispatch           |     yes      |          no           | `38b1341b02` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `fleet-hosted`            | `pkgs/fleet/hosted-worker/wrangler.toml`           | `.github/workflows/fleet-hosted-deploy.yml`               | push:main, workflow_dispatch           |     yes      |          no           | `b325f2742c` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `github-ci`               | `pkgs/github-ci/worker/wrangler.toml`              | `.github/workflows/github-ci-worker-deploy.yml`           | push:main, workflow_dispatch           |     yes      |          no           | `9081c0c4ce` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `lab-ops-hub`             | `pkgs/lab-ops-hub/wrangler.jsonc`                  | `.github/workflows/lab-ops-hub-deploy.yml`                | push:main, workflow_dispatch           |     yes      |          no           | `895fc6692d` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `pm-dispatch-hosted`      | `pm-stack/dispatch-hosted/wrangler.toml`           | `.github/workflows/pm-dispatch-hosted-deploy.yml`         | push:main, workflow_dispatch           |     yes      |          yes          | `aa92654245` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |
| `pm-notify`               | `pm-stack/notify-relay/wrangler.toml`              | `.github/workflows/pm-notify-deploy.yml`                  | push:main, workflow_dispatch           |     yes      |          no           | `f2c8ecb80f` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                     |

## Family (b) — Bespoke Registered Workers (`#28194`, 13 units)

| `unit_id`             | Config Path                                     | Primary Workflow (+ secondary)                             | Triggers                              | Versions API | Promote Before Health | Baseline SHA | Secret Names Referenced                                                                                                                                                         |
| --------------------- | ----------------------------------------------- | ---------------------------------------------------------- | ------------------------------------- | :----------: | :-------------------: | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `atlas-search-worker` | `pkgs/atlas-search/worker/wrangler.toml`        | `.github/workflows/atlas-search-worker-deploy.yml`         | push:main, workflow_dispatch          |     yes      |          no           | `1851c3049b` | `ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`, `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`, `GATE_TOKEN`, `SERVICE_TOKEN`                                                      |
| `d1-gateway`          | `pkgs/d1-gateway/worker/wrangler.jsonc`         | `.github/workflows/d1-gateway-deploy.yml`                  | push:main, workflow_dispatch          |     yes      |          no           | `a404ef5e06` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                                                                 |
| `decision-events`     | `pm-stack/decision-events-worker/wrangler.toml` | `.github/workflows/decision-events-worker-deploy.yml` (+1) | push:main, workflow_dispatch          |     yes      |          yes          | `null`       | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                                                                 |
| `desktop-commander`   | `pkgs/desktop-commander/worker/wrangler.toml`   | `.github/workflows/desktop-commander-auto-release.yml`     | push:main, workflow_dispatch          |     yes      |          no           | `6dbf9fb887` | `BRIDGE_ACCESS_CLIENT_ID`, `BRIDGE_ACCESS_CLIENT_SECRET`, `DESKTOP_COMMANDER_WORKER_CF_TOKEN`, `MACHINE_BEARER`                                                                 |
| `id-explorer`         | `pkgs/id-explorer/wrangler.jsonc`               | `.github/workflows/id-explorer-deploy.yml`                 | push:main, release, workflow_dispatch |      no      |          no           | `0b66db7ff4` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_CONTAINERS_TOKEN`                                                                                                  |
| `id-launchpad-worker` | `pkgs/id-explorer/wrangler.launchpad.jsonc`     | `.github/workflows/id-explorer-deploy.yml`                 | push:main, release, workflow_dispatch |      no      |          no           | `null`       | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_CONTAINERS_TOKEN`                                                                                                  |
| `mcpx-worker`         | `pkgs/mcpx/worker/wrangler.toml`                | `.github/workflows/mcpx-auto-release.yml`                  | push:main, workflow_dispatch          |     yes      |          no           | `6dbf9fb887` | `BRIDGE_ACCESS_CLIENT_ID`, `BRIDGE_ACCESS_CLIENT_SECRET`, `MACHINE_BEARER`, `MCPX_WORKER_CF_TOKEN`                                                                              |
| `message-bridge`      | `pkgs/message-bridge/worker/wrangler.jsonc`     | `.github/workflows/message-bridge-deploy.yml`              | push:main, workflow_dispatch          |     yes      |          no           | `d41137c2d6` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                                                                 |
| `muse-agent-handoff`  | `scripts/muse/handoff/worker/wrangler.jsonc`    | `.github/workflows/muse-handoff-upload.yml` (+1)           | workflow_dispatch                     |     yes      |          no           | `null`       | `MUSE_HANDOFF_PRODUCTION_ACCOUNT_ID`, `MUSE_HANDOFF_PRODUCTION_CF_API_TOKEN`, `MUSE_HANDOFF_STAGING_ACCOUNT_ID`, `MUSE_HANDOFF_STAGING_CF_API_TOKEN`                            |
| `pkarr`               | `pkgs/pkarr-worker/wrangler.jsonc`              | `.github/workflows/pkarr-worker-auto-release.yml` (+1)     | push:main, workflow_dispatch          |     yes      |          no           | `bcacc54f28` | `CLOUDFLARE_ACCOUNT_ID`, `PKARR_WORKER_CLOUDFLARE_API_TOKEN`                                                                                                                    |
| `pm-console-edge`     | `pm-stack/console/edge/wrangler.jsonc`          | `.github/workflows/pm-console-edge-deploy.yml` (+1)        | push:main, workflow_dispatch          |     yes      |          yes          | `null`       | `CF_PM_EDGE_PROMOTE_ACCOUNT_ID`, `CF_PM_EDGE_PROMOTE_API_TOKEN`, `CF_PM_EDGE_UPLOAD_ACCOUNT_ID`, `CF_PM_EDGE_UPLOAD_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN` |
| `pm-service`          | `pm-stack/pm-service/wrangler.toml`             | `.github/workflows/pm-service-deploy.yml`                  | push:main, workflow_dispatch          |     yes      |          yes          | `672bf65d51` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                                                                                                                                 |
| `voice-line`          | `pm-stack/voice-line-worker/wrangler.toml`      | `.github/workflows/voice-line-worker-deploy.yml` (+1)      | workflow_dispatch                     |     yes      |          no           | `null`       | `CLOUDFLARE_VOICE_LINE_PROMOTION_TOKEN`, `CLOUDFLARE_VOICE_LINE_UPLOAD_TOKEN`                                                                                                   |

## Family (c) — Unregistered Live Workers (`#28195`, 2 units)

Both are absent from `pm-stack/platform/workers.json` and deploy only via manual `workflow_dispatch`.

| `unit_id`                  | Config Path                                          | Primary Workflow (+ secondary)                      | Triggers          | Versions API | Protected Environments                                           | Secret Names Referenced                          |
| -------------------------- | ---------------------------------------------------- | --------------------------------------------------- | ----------------- | :----------: | ---------------------------------------------------------------- | ------------------------------------------------ |
| `bedside-and-away-backend` | `pkgs/bedside-and-away/external/cf-build.mjs`        | `.github/workflows/bedside-and-away-release.yml`    | workflow_dispatch |     yes      | `bedside-and-away-production`, `bedside-and-away-version-upload` | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`  |
| `id-mail`                  | `nixos/services/id-mail/worker/cloudflare.config.ts` | `.github/workflows/id-mail-worker-publish.yml` (+1) | workflow_dispatch |     yes      | `mail-worker-production` (bootstrap pending `#23060`)            | `ID_MAIL_WORKER_CF_TOKEN_MAIL_WORKER_PRODUCTION` |

Note: `bedside-and-away-release.yml` also reads repo `vars`: `BEDAWAY_TURSO_URL`, `BEDAWAY_GATEWAY_ORIGIN`, `BEDAWAY_WORKER_URL`.

## Family (d) — External, Excluded & Census-Only Workers (`#28196`, 12 entries)

| `unit_id`                     | Kind                | Config Path                                           | Status                  | Secret Names Referenced                                                       | Notes                                                                                       |
| ----------------------------- | ------------------- | ----------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| `agent-inbox`                 | `record-only`       | —                                                     | `external-source`       | `ADMIN_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`, `TURSO_TOKEN` | Source in `dezren39/hatch-personal`; `pkgs/external-workers/agent-inbox-deploy.sh`          |
| `webhook-gateway`             | `record-only`       | —                                                     | `external-source`       | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                               | Source in `dezren39/hatch-personal`; `pkgs/external-workers/webhook-gateway-deploy.sh`      |
| `webhook-gateway-sink`        | `record-only`       | —                                                     | `external-source`       | `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`                               | Source in `dezren39/hatch-personal`; `pkgs/external-workers/webhook-gateway-sink-deploy.sh` |
| `fleet-gh-cache`              | `census-live-only`  | —                                                     | `census-live-no-source` | —                                                                             | Census 2026-12-14: live Worker, no in-repo source located                                   |
| `ledger-svc`                  | `census-live-only`  | —                                                     | `census-live-no-source` | —                                                                             | Census 2026-12-14: live Worker, source in `dezren39/hatch-personal`                         |
| `queue-transport-alert`       | `census-live-only`  | —                                                     | `census-live-no-source` | —                                                                             | Census 2026-12-14: retired source leftover                                                  |
| `id-d1-journal-poc`           | `excluded-wrangler` | `pkgs/id/worker-poc/d1-journal-poc/wrangler.toml`     | `excluded`              | —                                                                             | PoC, not deployed                                                                           |
| `id-hosted-worker`            | `excluded-wrangler` | `pkgs/id/hosted-worker/wrangler.toml`                 | `excluded`              | —                                                                             | Local-only scaffold (+1 test workflow)                                                      |
| `id-roc-kit-room-poc`         | `excluded-wrangler` | `pkgs/id/examples/roc-kit-live/room/wrangler.jsonc`   | `excluded`              | —                                                                             | Example wrangler project, not deployed                                                      |
| `id-worker-poc`               | `excluded-wrangler` | `pkgs/id/worker-poc/wrangler.toml`                    | `excluded`              | —                                                                             | PoC, not deployed                                                                           |
| `pm-console-edge-init`        | `excluded-wrangler` | `pm-stack/console/edge/init/wrangler.jsonc`           | `excluded`              | —                                                                             | Bootstrap helper config, not standalone Worker                                              |
| `private-laptop-bridge-smoke` | `excluded-wrangler` | `pm-stack/private-laptop-bridge/cloudflare.config.ts` | `excluded`              | —                                                                             | Smoke fixture (+2 smoke workflows; `#28195`)                                                |

Companion non-standalone configs tracked in `companion_configs[]`:

- `pkgs/cold-store-reaper/worker/wrangler.toml.example` (`cold-store-rehydrator`)
- `pkgs/fleet/hosted-worker/wrangler.kv-preview-configured.toml` (`fleet-hosted`)
- `pkgs/fleet/hosted-worker/wrangler.kv-preview-empty.toml` (`fleet-hosted`)
- `pkgs/id/hosted-worker/wrangler.test.toml` (`id-hosted-worker`)
- `pm-stack/console/edge/wrangler.config.ts` (`pm-console-edge`)

Also tracked: census 2026-12-14 flags live Worker name `cold-store-reaper` vs repo deployment name `cold-store-rehydrator` (`#28196`).

## Family (e) — Missing Baselines (`#28197`, 8 Workers — orthogonal overlay)

Tracked via `secondary_families: ["e-baseline-missing"]` and `baseline_missing: true` so structural families remain unfragmented.

| `unit_id`                  | Structural Family | Current Workflow                                      | Probe URL                                                         | Expect Field |
| -------------------------- | ----------------- | ----------------------------------------------------- | ----------------------------------------------------------------- | ------------ |
| `bedside-and-away-backend` | `c-unregistered`  | `.github/workflows/bedside-and-away-release.yml`      | `vars.BEDAWAY_WORKER_URL` + `/api/health`                         | —            |
| `decision-events`          | `b-bespoke`       | `.github/workflows/decision-events-worker-deploy.yml` | `https://decision-events.developing-today.workers.dev/health`     | `version`    |
| `drive-door`               | `a-wrapper`       | `.github/workflows/drive-door-deploy.yml`             | `https://drive-door.developing-today.workers.dev/version`         | `version`    |
| `id-launchpad-worker`      | `b-bespoke`       | `.github/workflows/id-explorer-deploy.yml`            | `https://id-launchpad.developing-today.workers.dev/version`       | `version`    |
| `id-mail`                  | `c-unregistered`  | `.github/workflows/id-mail-worker-publish.yml`        | — (POST-only Worker)                                              | —            |
| `muse-agent-handoff`       | `b-bespoke`       | `.github/workflows/muse-handoff-upload.yml`           | `https://muse-agent-handoff.developing-today.workers.dev/version` | `version`    |
| `pm-console-edge`          | `b-bespoke`       | `.github/workflows/pm-console-edge-deploy.yml`        | `https://pm.security.cab/console/health`                          | `version`    |
| `voice-line`               | `b-bespoke`       | `.github/workflows/voice-line-worker-deploy.yml`      | `https://voice-line.developing-today.workers.dev/version`         | `version`    |

---

## Recommended Cutover Sequence

1. **Family (e) — Plan-only baseline seeding (`#28197`)**:
   Probe live `/version` (or `/console/health` / `/health`) for the 6 registered null-baseline Workers via Actions once Fleet holds the CF token; record only verified 40-char SHAs and leave unverified units explicitly `baseline: none` for conservative staged selection.
2. **Family (a) — Shared-wrapper cutover (`#28193`, 3 waves)**:
   - Wave 1 (standard stateless/D1 wrappers): `fleet-hosted` (pilot) → `github-ci` (normalize direct script call) → `fleet-conductor-hosted`, `drive-door`, `fleet-git-rehost`, `pm-notify`.
   - Wave 2 (secrets/DO/legacy-cleanup wrappers): `developing-today-backup` (`BACKUP_*` vault injection), `cold-store-rehydrator` (retire 3 legacy manual workflows after cutover), `pm-dispatch-hosted` (explicit DO post-health restore contract).
   - Wave 3 (container-bound): `cf-container-hello`, `lab-ops-hub` (image-digest binding per `#24498`).
3. **Family (b) — Bespoke cutover (`#28194`, U6 order + protected envs)**:
   - Wave 1 (no protected env, already 0%-staged): `d1-gateway` → `message-bridge`.
   - Wave 2 (single protected env + scoped CF token in Fleet vault): `pkarr` → `mcpx-worker` → `desktop-commander` → `atlas-search-worker`.
   - Wave 3 (multi-step/dispatch-only/DO): `pm-service` → `decision-events` → `pm-console-edge` (reconcile `/console/health` in `units.json`) → `voice-line` → `muse-agent-handoff`.
   - Wave 4 (split shared workflow): split `id-launchpad-worker` from `id-explorer` (`id-explorer-deploy.yml`) with container digest binding (`#24498`).
4. **Family (c) — Register & migrate (`#28195`)**:
   Add `id-mail` and `bedside-and-away-backend` to `pm-stack/platform/workers.json`; consume `#23060` (`mail-worker-production` bootstrap) and decide health/version contract for POST-only `id-mail`.
5. **Family (d) — External import or retire (`#28196`)**:
   Verify live script/bindings via Cloudflare API for `agent-inbox`, `webhook-gateway`, `webhook-gateway-sink`, `ledger-svc`, `fleet-gh-cache`, `queue-transport-alert`, and `cold-store-reaper` vs `cold-store-rehydrator`; import source into repo or manually retire (never destroy-and-recreate). Re-review the 6 excluded configs by `2027-03-01`.

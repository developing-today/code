# Running the stack as services

The PM stack deploys on laptop host `amd` with one `nixos-rebuild switch`, per `pm-stack/README.md`. User units run the first-party services; containers run Kaneo, Postgres, Pad, and Grist; Cloudflare Workers run the edge services. Ports are registered in `pm-stack/PORTS.md`. This chapter lists the services as deployed in the surveyed tree, and names the one gap in that picture.

## First-party user units

The deployment frame names four units declared in the NixOS module `nixos/services/pm-stack`:

| Unit            | Service                                                           | Port                                    |
| --------------- | ----------------------------------------------------------------- | --------------------------------------- |
| `pm-aggregator` | The aggregator dashboard (`pm-stack/aggregator/`)                 | 4870, plus freshness IPC on 4871        |
| `pm-projector`  | The projector (`pm-stack/projector/`)                             | 7801                                    |
| `pm-dispatch`   | The dispatch intake service (`pm-stack/dispatch/`)                | 4879, public as `dispatch.security.cab` |
| `pm-tunnel`     | The Cloudflare Tunnel unit (`pm-stack/systemd/pm-tunnel.service`) | —                                       |

The console runs as unit `pm-console` on port 4872 (`pm-stack/console/`). It has no `pkgs/pm-console` package; its deploy runs through `console/install.sh` and `console/redeploy.sh` and the edge release path. `nixos/services/pm-stack` declares no console unit: `pm-stack/console/install.sh` copies `pm-console.service` and the `pm-console-expose`, `pm-console-redeploy` and `pm-console-android-release` timers from `pm-stack/systemd/` into `~/.config/systemd/user/` and enables them, and `redeploy.sh` runs that installer for each release (D16, settled in source).

ready-for-agent runs as a systemd user unit from `pm-stack/ready-for-agent/systemd/`, serving its UI and GraphQL on port 6056.

## Unit and timer files in `pm-stack/systemd/`

The repo carries these unit files:

- `pm-aggregator`
- `pm-console`
- `pm-dispatch`
- `pm-tunnel`
- `pm-host-health` (service and timer) — the host-health collector, on a 5-minute timer (`OnCalendar=*-*-* *:00/5:00`).
- `pm-invariant-sweeper` (service and timer) — the invariant sweep across the Kaneo-synced repos (`OnCalendar=*-*-* 05:47:00`).
- `pm-kaneo-sync-guard` (service and timer) — the sync guard, hourly (`OnCalendar=hourly`).
- `pm-plan-reconcile` (service and timer) — daily plan reconciliation diff (`OnCalendar=*-*-* 06:15:00`, `RandomizedDelaySec=10min`, `TimeoutStartSec=120`; repo-shipped, tracked in `doc/fleet-schedule-registry.md`).
- `pm-quota-watchdog` (service and timer) — every 15 minutes (`OnCalendar=*:3/15`, `RandomizedDelaySec=20`).
- `pm-console-expose` (service and timer) — every 15 minutes after boot (`OnBootSec=5min`, `OnUnitActiveSec=15min`, `RandomizedDelaySec=60`).
- `pm-console-redeploy` (service and timer) — every minute after boot (`OnBootSec=2min`, `OnUnitActiveSec=1min`).
- `pm-console-android-release` (service and timer) — builds and releases the console Android APK (`OnBootSec=6min`, `OnUnitActiveSec=10min`, `RandomizedDelaySec=30`); the console itself serves the APK.

Units also live beside their components: `aggregator/systemd/` for the aggregator's units, `ready-for-agent/systemd/` for its unit, and `pm-stack/external-comms/` for the external-comms pusher service and timer.

Which of the repo copies are installed as-is and which are rendered by Nix is UNVERIFIED from the surveys. The NixOS module is the deploy-time declaration for the main units; the repo files are the record to read, with that caveat attached.

Since #8171, pm-git-sync never restarts PM services. Deploy is by merge, then `nixos-rebuild switch`.

## Containers

`pm-stack/compose.yml` and the per-app compose files run:

- **Kaneo** — container port 5173, bound to `127.0.0.1:5173`, public as `https://kaneo.security.cab` through the `amd-6-pm-stack` tunnel. The image is the upstream `ghcr.io/usekaneo/kaneo:2.47.0`, pinned by digest (D1).
- **Postgres 16** — Kaneo's sidecar, volume `pm-stack_postgres_data`, no host port.
- **Pad** — `127.0.0.1:7777`, plus tailnet.
- **Grist** — `127.0.0.1:8484`, plus tailnet, from `pm-stack/grist/compose.yml`. Its image line carries a digest and no tag (D2).

## Workers

The coverage ledger assigns 12 Workers to this book. Their deployment state, as surveyed:

| Worker                     | Config                                                                  | State as surveyed                                                                                                                                                                                                                                                                             |
| -------------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `decision-events`          | `pm-stack/decision-events-worker/wrangler.toml`                         | In service; deployed from GitHub Actions (`decision-events-worker-deploy.yml`)                                                                                                                                                                                                                |
| `voice-line`               | `pm-stack/voice-line-worker/wrangler.toml`                              | In service                                                                                                                                                                                                                                                                                    |
| `pm-notify` (notify-relay) | `pm-stack/notify-relay/wrangler.toml`                                   | In service; deployed from GitHub Actions (`pm-notify-deploy.yml`, #14950; originally deployed by hand 2026-11-26) at `https://pm-notify.developing-today.workers.dev` (D5 resolved)                                                                                                           |
| `pm-console-edge`          | `pm-stack/console/edge/wrangler.jsonc`, plus `edge/init/wrangler.jsonc` | Deployed from Actions; its route is attached by the host script `pm-stack/console/scripts/expose.py` after a health check                                                                                                                                                                                      |
| `pkarr`                    | `pkgs/pkarr-worker/wrangler.jsonc`                                      | Pkarr relay Worker, with its Durable Object store and rate limiters                                                                                                                                                                                                                           |
| `lab-ops-hub`              | `pkgs/lab-ops-hub/wrangler.jsonc`                                       | Worker with LiveRoom and CrawlerContainer Durable Objects, D1 `labops-db`, R2 `labops-files`                                                                                                                                                                                                  |
| `cf-container-hello`       | `pkgs/cf-container-hello/wrangler.jsonc`                                | Containers probe Worker                                                                                                                                                                                                                                                                       |
| `muse-agent-handoff`       | `scripts/muse/handoff/worker/wrangler.jsonc`                            | Handoff Worker, Handoff Durable Object                                                                                                                                                                                                                                                        |
| `github-ci`                | `pkgs/github-ci/worker/wrangler.toml`                                   | GitHub webhook receiver Worker for fleet CI events, persisting to D1 `fleet-platform` and `fleet-queue` via the `D1GW` (`d1-gateway`) service binding (`d1gw://fleet-platform`, `d1gw://fleet-queue`, #13844; originally Turso, #5693); config lives at `pkgs/github-ci/worker/wrangler.toml` |
| exec door (security.cab)   | —                                                                       | No wrangler config found in the repo census; documented in home config and the #13404 / #13657 / #13774 issue family                                                                                                                                                                          |
| pm-stack aggregator worker | —                                                                       | Named by the #13844 audit as a Cloudflare Worker writing `fleet-platform`; no wrangler config exists in `pm-stack/aggregator/`, and its deploy path is UNVERIFIED                                                                                                                             |
| pm-stack dashboard worker  | —                                                                       | Named by the audit as a reader and writer of `fleet-platform` ingest families; no wrangler config found in the census                                                                                                                                                                         |

The platform registry itself, `pm-stack/platform/workers.json`, lists 35 Workers across the estate (33 in service — 29 deployed through GitHub Actions, 4 deployed by hand — and 2 not deployed, D6). The console's Platform screen at `#more/platform` is drawn from that file.

The D5 caveat is resolved: the relay is in service (originally deployed by hand on 2026-11-26 and now deployed from GitHub Actions via `pm-notify-deploy.yml`, #14950), its heartbeat target, `stack.silent` push, and answer-intake routes exist in production, and `GET /status` on the relay is live. What remains is the laptop-side wiring (the aggregator's `PM_AGG_NOTIFY_RELAY_URL`) and the real-device dead-man's-switch drill, both #14950 — until that wiring lands, procedures in this book that involve phone answers still route them to the laptop aggregator. See [Health checks and the heal stack](health-and-healing.md) for the detection layer that does run.

## Operating the services from the console

The console's Services view, `#more/services`, lists the systemd units the console manages. Per unit it offers an action through `POST /console/api/services/&lt;unit&gt;/&lt;action&gt;` and logs through `GET /console/api/services/&lt;unit&gt;/logs?lines=`. The manageable set is an allowlist in `console/src/ops.ts`, in `manageable()`. A unit outside the allowlist is operated from the host, not from the phone.

## Port registry

Read `pm-stack/PORTS.md` for the registry. The load-bearing assignments: 4870 aggregator, 4871 freshness IPC, 4872 console, 4879 dispatch, 5173 Kaneo, 6056 ready-for-agent, 7777 Pad, 7801 projector, 8484 Grist. The registry's last audit date in the surveyed tree is 2026-11-05.

Sources. survey/apps.md §1–§8, §26, §36, and the Nix packages summary; coverage-ledger.md Table A; survey/disagreements.md D1, D2, D5, D6. Ground truth: laptop clone at 4d937b3, 2026-11-23.

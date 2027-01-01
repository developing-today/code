# The PM stack's Cloudflare config, from the repository

Slice 1 of
[developing-today/code#13495](https://github.com/developing-today/code/issues/13495):
the hostname's route, its sign-in gate and the edge Worker's settings
are described in [`state.json`](state.json) and applied by
[`apply.py`](apply.py), by the workflow
`pm-cloudflare-config.yml`, with the repository's own secrets.

## What is here

- `state.json` — the declared account state: hostname (`pm.security.cab`),
  tunnel (`amd-6-pm-stack`, `console_port: 4872`), the Access application
  (`session_duration: "24h"`, nested `cookie` with `same_site_cookie_attribute: "lax"`, `http_only_cookie_attribute: true`, `cookie.session_duration: "720h"`)
  and its
  owner policy, the five `public_paths` that bypass sign-in
  (`/.well-known/assetlinks.json`, `/manifest.webmanifest`, `/icons`,
  `/console/device`, `/console/edge`), proxied DNS, the edge Worker
  (`pm-console-edge`, `route: true`, `direct: "on"`), and the Worker's
  secrets (env-var names only; values come from the environment at apply
  time).
- `apply.py` — enforces the state through Cloudflare's API using the
  workflow-owned `cloudflare.py` module, in gate-first order. CLI flags:
  `--check` (the default; reports what would change, exits `1` if drift is
  found, and changes nothing), `--apply` (makes the changes; mutually
  exclusive with `--check`), `--refresh-tokens` (uploads current repository
  token values even when secret names already exist; requires `--apply` and
  `worker.direct == "on"`), and `--state <PATH>` (overrides the default
  `state.json` next to `apply.py`). It keeps nothing on the machine it runs
  on: no console file, no unit, no remembered markers. The state file is
  the memory.
- `cloudflare.py` — Cloudflare API helpers for the repository applier;
  the laptop script does not import them or manage repository-owned state.
- `test_model.py` — in-memory Cloudflare account model (`Account`)
  used by `test_apply.py` to exercise gate-first ordering, idempotency,
  and secret handling without live API calls.
- `test_apply.py` — checks the declared state and applier against the
  `test_model.py` account model. Tunnel ingress is tested separately with
  `pm-stack/console/scripts/test_expose.py`.

Run the model and boundary tests:

```sh
python3 -I infra/pm-cloudflare/test_apply.py
python3 -I pm-stack/console/scripts/test_expose.py
```

## Secrets (repository secrets, never in the repo)

| Variable                                                                               | Repository secret                  | What it is                                                                                                                                             |
| -------------------------------------------------------------------------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `PMCF_CLOUDFLARE_TOKEN`                                                                | `PMCF_CLOUDFLARE_TOKEN`            | the Cloudflare API token; source it from `cloudflare.api-token-account-wide`                                                                           |
| `PMCF_OWNER_EMAIL`                                                                     | `PMCF_OWNER_EMAIL`                 | whose sign-in is let in                                                                                                                                |
| `PMCF_GITHUB_TOKEN`                                                                    | `PMCF_GITHUB_TOKEN`                | the Worker automation token; source it from `github.developing-today-code-automation`                                                                  |
| `PMCF_QUEUE_TOKEN`                                                                     | `PMCF_QUEUE_TOKEN`                 | the Worker queue store token; source it from `turso.fleet-queue-rw-token`                                                                              |
| `PMCF_BRIDGE_TOKEN`                                                                    | `PMCF_BRIDGE_TOKEN` (optional)     | the PM stack bridge token; source it from `bridge.pm-stack-token`                                                                                      |
| `PMCF_BROKER_ACCESS_ID` / `PMCF_BROKER_ACCESS_SECRET`                                  | same names (optional, pair)        | Cloudflare Access service-token pair uploaded to the Worker as `QUEUE_BROKER_ACCESS_ID` and `QUEUE_BROKER_ACCESS_SECRET` for the queue transport watch |
| `PMCF_GITHUB_APP_ID`, `PMCF_GITHUB_APP_PRIVATE_KEY`, `PMCF_GITHUB_APP_INSTALLATION_ID` | same names (optional, all-or-none) | GitHub App credentials uploaded to the Worker when all three are supplied                                                                              |
| `PMCF_GOOGLE_CLIENT_ID` / `PMCF_GOOGLE_CLIENT_SECRET`                                  | same names                         | Google sign-in (optional)                                                                                                                              |

Google sign-in credentials must be supplied as a pair. When both are
omitted, an existing Google identity provider is preserved; the applier
never sends empty credentials to Cloudflare.

The queue broker Access pair (`PMCF_BROKER_ACCESS_ID` / `PMCF_BROKER_ACCESS_SECRET`)
follows the same both-or-neither rule: supply both or omit both, and
when omitted any existing Worker secrets are left alone.

## Ownership boundary

The laptop user timer
[`pm-console-expose.timer`](../../pm-stack/systemd/pm-console-expose.timer)
(`OnBootSec=5min`, `OnUnitActiveSec=15min`, `RandomizedDelaySec=60`,
cataloged under Surface 2b of
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md))
runs `expose.py` to manage only the named tunnel's ingress for its
local console. [`pm-cloudflare-config.yml`](../../.github/workflows/pm-cloudflare-config.yml)
runs only on `push` to `main` (path-filtered validation/tests) and
`workflow_dispatch` (inputs: `mode` `check|apply`, default `check`;
`refresh_tokens` boolean, default `false`; no cron trigger), and remains
the sole applier for the Access application and policy, DNS, Worker
route and Worker settings.

The app's Cloudflare screen says where the configuration was last
applied from: the latest successful dispatched run of this
workflow on main, with its commit, completion time and a link to
the run (the console's `cloudflare-apply` read). It says provenance
is unavailable when no successful apply is on record.

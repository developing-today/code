# The Workers, as one platform

This repository holds thirty-five Cloudflare Workers (registry counts
verified 2026-12-29 at `a834388`). The registry records thirty-three in
service and two not deployed (`id-worker-poc` and `id-d1-journal-poc`).
Twenty-nine in-service entries use Actions release workflows (including
`pm-search-door` via `pm-search-door-deploy.yml`, `id-nav` via
`id-nav-auto-release.yml`, `atlas-search` via
`atlas-search-worker-deploy.yml`, `pkarr` via
`pkarr-worker-auto-release.yml`, and `bedside-and-away-backend` via
`bedside-and-away-release.yml`); four in-service entries still use
by-hand release paths (`agent-inbox`, `webhook-gateway`,
`webhook-gateway-sink`, and `ledger-svc`). By-hand release paths do not
automatically refresh `lastDeployedCommit` in the registry.

[`workers.json`](workers.json) lists all thirty-five: where each lives,
what it does, whether it is in service, how it gets there, and what
joining the platform means for it. The PM app's Platform screen (More,
Platform) is drawn from that file, read from the repository by the
edge, so the list changes with a merge and needs no machine.

## What "one platform" means

A Worker has joined when all of these are true:

1. **It is in the list**, under the name in its wrangler file.
2. **It is deployed from Actions.** A push to main that touches it
   uploads a version, puts it in service, asks it which version it is,
   and puts the previous one back if it does not answer as the new one.
   The PM console's release (`pm-stack/console/edge/release.mjs`) does
   this already, including standing a Worker up where there is none; it
   is the pattern to reuse, not to copy by hand.
3. **It says which version it is** at an address that needs no sign-in,
   so the deploy can check it and the Platform screen can show it.
4. **Its secrets are named in the repository and set by the deploy**,
   from the repository's own secret store, not typed on a machine.
5. **It is seen from the app**: its last deploy on the Platform screen,
   and anything it raises as one of the app's notifications.

After that, Workers that do one job together are merged where merging
removes a moving part: the decision events and the queue's alert into
the PM console's own state, the fleet's doors behind the console's
sign-in. Each merge is its own issue. What is left is tracked in
developing-today/code#13504.

## Keeping the list true

`workers.test.ts` holds the list to the repository: every tracked
wrangler file (plus tracked non-wrangler prebuilt manifest generators,
currently `pkgs/bedside-and-away/external/cf-build.mjs` for
`bedside-and-away-backend` and `nixos/services/id-mail/worker/config.json`
for `id-mail`) is in it under its own name and directory,
nothing is in it that is not in the repository, a workflow it names
exists, can be started by hand and works in that Worker's directory,
and `not deployed` or internal-only RPC Workers (`workers_dev = false`,
`WorkerEntrypoint`, no default `fetch` export — currently `ledger-svc`)
carry `address: null`. It runs with the nightly pm-stack tests. A
Worker added, moved or renamed without the list being told fails there.

`state` is not something the repository can know. It was checked from
outside on the day in `checked` by asking each Worker's address: one
that is not deployed answers with Cloudflare's own "nothing here"
(error 1042), and anything else is the Worker's own answer. The edge
now checks the Workers it holds a service binding to itself, on a
schedule (#15793, steps 1–2 of #13494): it asks each by the binding
for the commit it was deployed from — a Worker cannot ask another on
the same account by its public address without a setting the console
does not have — and keeps the answers, shown in its health answer.
The edge holds service bindings (`WORKER_BINDINGS` in
`pm-stack/console/edge/src/worker-checks.ts` and `services` in
`pm-stack/console/edge/wrangler.jsonc`) for public HTTP in-service
Workers other than itself (currently 30 bindings plus its own self
record, covering 31 of the 33 in-service Workers; `id-nav` is not yet
wired into `WORKER_BINDINGS`); internal-only RPC Workers
(`RPC_ONLY_WORKERS`, currently `ledger-svc`) have no default `fetch`
handler and intentionally carry no HTTP probe binding, while the
hand-written `state` still covers the Workers that are not deployed,
which have nothing to ask. The Platform screen drawing the edge's
checks in its place is step 3 of #13494.

The Platform screen says "last deploy" only for a Worker whose list
entry has `"runDeploys": true` (currently only `pm-console-edge`): its
workflow, when it succeeds, has put the commit it ran on into service
(the PM console's does: it uploads, puts in service, checks, and fails
otherwise). Where a deploy goes in steps or requires manual promotion
(for example, `bedside-and-away-release.yml` or operator-recovery
workflows), a run that succeeded is shown as a run, and nothing is
claimed about what is serving.

## Adding a Worker

Add it to `workers.json` in the same change that adds its wrangler
file: `name` as in that file, `path` its directory, `group` what it
belongs to, `state` and `deploy` as they are, `workflow` when Actions
deploys it (and `runDeploys` when a run that succeeds is a deploy),
`address` when it is in service and exposes a public HTTP surface
(`null` when not deployed or internal RPC-only), and `next` in a
sentence.

## Scheduled CI Consumers

The worker inventory in `pm-stack/platform/workers.json` is consumed on
recurring schedules by the following GitHub Actions workflows (all also
support `workflow_dispatch` and are catalogued in
`doc/fleet-schedule-registry.md`):

- `.github/workflows/fleet-delivery.yml` (`fleet-delivery`): every 30 minutes
  (`7,37 * * * *` UTC).
- `.github/workflows/pm-console-nightly.yml` (`pm-console nightly`): daily at
  07:17 UTC (`17 7 * * *`).
- [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml)
  (`pm-stack tests`): daily at 07:17 UTC (`17 7 * * *`) plus
  `workflow_dispatch`, running `bun test` in `pm-stack/platform` in both job
  `pm-search` (step `Test the Platform Worker inventory`) and job `test`
  (step `Test the list of Workers against the repository`), catalogued under
  Surface 4 in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).
- `.github/workflows/drift-census.yml` (`drift census`): daily at 08:17 UTC
  (`17 8 * * *`).

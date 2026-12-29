# Cloudflare rehost — Workers + R2 smart-HTTP git server (#8584)

The fifth backup copy: a **cloneable** git endpoint for the four
fleet repos that survives both a GitHub-side failure and the backup
laptop being down. Surface chosen by Drew 2026-11-24 ("Go with
Workers + R2 smart-HTTP instead", recorded on #8584) over the
evaluation's Tunnel recommendation — see
`../docs/CLOUDFLARE-REHOST-EVALUATION.md`.

## Shape

```
backup mirror (laptop)                    Cloudflare
─────────────────────                     ─────────────────────────────
bin/rehost_publish.py   ── rclone ──▶     R2 bucket fleet-git-rehost
  pack-objects --all                        <owner>/<repo>/packs/<hash>.pack
  refs.json                                 <owner>/<repo>/refs.json
                                                  │ reads
git clone https://git.security.cab/…  ──▶ Worker fleet-git-rehost
```

- **Publisher** (`../bin/rehost_publish.py`, all-repos driver
  `../bin/rehost_publish_all.py`): per repo, builds ONE
  self-contained pack holding every object in the mirror
  (`git pack-objects --all --delta-base-offset`) plus a `refs.json`
  index (HEAD symref + oid, refs/heads + refs/tags with peeled tag
  targets, pack key). Upload order is the consistency rule: pack
  first (read back, SHA-256 compared), refs.json last (read back,
  byte compared) — refs.json is the commit point. Packs from older
  generations are pruned except the current and previous.
- **Worker** (`worker/`, binding `REHOST` -> R2 bucket `fleet-git-rehost`,
  `workers_dev: true`, custom domain `git.security.cab`): a thin
  protocol-v0 shell and read-only JSON query API over the published R2
  objects. `GET /<owner>/<repo>/info/refs?service=git-upload-pack` renders
  the advertisement from `refs.json`; `POST /<owner>/<repo>/git-upload-pack`
  validates the wants against published oids, answers `NAK`, and streams
  the selected pack from R2 (supporting both legacy single-pack `refs.json`
  and immutable `generations/<generation_id>/manifest.json` multi-pack
  layouts, with automatic fallback to the base/full pack if a delta pack
  is missing). Also serves `GET /version` (`#15793`, unauthenticated
  `{ok, service, version}` from `VERSION`) and the freshness-tagged
  `/api/v1/*` JSON query API (`worker/src/api.js`, `#32234`). Read-only
  by construction: `git-receive-pack` and `?service=git-receive-pack`
  return `403`. Plain-text landing summaries are also served at `/`
  (published repo list) and `/<owner>/<repo>` (`HEAD`, `head_ref`,
  eligible ref count, `generated_at`, and clone command, or `404` when
  absent). Non-GET `/version` or `/<owner>/<repo>/info/refs` and
  non-POST `/<owner>/<repo>/git-upload-pack` return `405`; unsafe path
  characters, missing or non-`git-upload-pack` `?service=` parameters,
  and empty or malformed `git-upload-pack` bodies return `400`; missing
  R2 pack objects return `500`; and all non-API responses carry
  `Cache-Control: no-store` and `Referrer-Policy: no-referrer`.
- **Schedule**: `github-backup-rehost.timer`, daily 03:20 + 30m
  randomized delay (`Persistent=true`) on the laptop, after the 00:00
  fetch, 02:15 mirror sync, and 02:30 Drive bundles via
  `github-backup-drive.timer` (which replaced the retired 01:30
  `github-backup-r2.timer` in [`nixos/home/github-backup.nix`](../../../nixos/home/github-backup.nix)); the
  legacy 04:10 `github-backup-freshness.timer` is retired locally in
  favor of the hosted freshness probe. Registry row in
  [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (recorded as
  installed-but-disabled 2026-12-05 until the local mirror plan covers
  all four fleet repos; [`../systemd/install-units.sh`](../systemd/install-units.sh) installs and
  enables only the five active laptop timers — `fetch`, `reconcile`,
  `drain`, `mirror`, and `rehost` — omitting both the retired
  `github-backup-r2.timer` and the retired local
  `github-backup-freshness.timer`).
- **Credentials**: the publisher uses a dedicated Object Read & Write
  R2 token scoped to `fleet-git-rehost` (`cloudflare.r2-rehost-*`). The
  `supabase-backups` bundle token cannot write this bucket.
- **Verification**: the hosted four-leg freshness probe
  ([`.github/workflows/github-backup-hosted-freshness.yml`](../../../.github/workflows/github-backup-hosted-freshness.yml),
  `../bin/hosted_freshness.py`) runs the `cloudflare_rehost` leg,
  comparing the HEAD oid in this Worker's live advertisement at
  `git.security.cab` against each source repo's GitHub default-branch
  head and judging lag against the leg's SLO.

## Protocol notes (what v0-with-pregenerated-packs means)

- No `multi_ack` / side-band is advertised, so negotiation is the
  simple form: the client lists wants and haves, the server answers
  `NAK` and streams the pack selected by `selectPack()` (either a
  delta pack from `packs` / `generations/<id>/manifest.json` when
  available and matching, or the full base pack as fallback).
- `deepen` (shallow) requests are not honored with a shallow pack;
  the client receives full history. Clones are always complete.
- Wants must name published objects (ref tips, peeled tag targets,
  HEAD). Anything else is refused in-band with an `ERR` pkt-line —
  this is a backup of exactly four repos, not a general git host.
- The pack is streamed from R2 through the Worker; nothing is
  buffered in Worker memory, so repo size is an R2/bandwidth
  question, not a Worker-limits one.
- git's HTTP transport sends larger upload-pack requests compressed;
  `readRequestBodyBounded()` in `worker/src/index.js` stream-decompresses
  `Content-Encoding: gzip` and `deflate` (plus `identity`) with a hard
  1 MiB (`1024 * 1024` bytes) decompressed body cap before parsing
  pkt-lines, returning `400` on oversized or malformed payloads.

## JSON query API (`/api/v1/*`, `worker/src/api.js`)

Read-only `GET` endpoints (`#32234`, `#32332`, `#32402`) returning freshness-tagged
JSON (`stale_after_seconds` defaults to `3600` for `github-hosted-sync`,
else `93600`; `Cache-Control: public, max-age=15` on `200`, `no-store` on
errors):

- `GET /api/v1/repos` — list the four published repos (`developing-today/code`,
  `developing-today/fleet`, `developing-today-forks/openchamber`,
  `developing-today-forks/opencode`) with `head`, `head_ref`,
  `generated_at`, `stale`, and `read_only`.
- `GET /api/v1/<owner>/<repo>/status` — repo status, ref counts
  (`refs_count`, `heads_count`, `tags_count`, `pull_refs_count`,
  `tombstones_count`), `generation_id`, `pack_bytes`, `incremental`,
  `offline_mode`, and freshness metadata (`503` if manifest unavailable).
- `GET /api/v1/<owner>/<repo>/refs` — paginated refs with optional
  `prefix` (max 512 chars), `cursor`, `limit` (default `100`, max `500`),
  and `include_tombstones` (`1`/`true`).
- `GET /api/v1/<owner>/<repo>/pulls` — paginated PR list from optional
  `<owner>/<repo>/pulls.json` (`state=open|closed|all`, `cursor`, `limit`
  default `50`, max `100`; returns `source: "unavailable"` with empty
  `pulls` when absent).
- `GET /api/v1/<owner>/<repo>/pulls/<number>` — single PR entry from
  `pulls.json`, or `404` `pull_not_found`.
- `GET /api/v1/<owner>/<repo>/pulls/<number>/comments` — paginated issue
  and inline review comments from `<owner>/<repo>/pulls-meta/<number>.json`
  (`kind=all|issue|review`, `cursor`, `limit` default `50`, max `100`;
  returns `completeness: "unavailable"` and `source: "unavailable"` with
  empty `comments` when absent).
- `GET /api/v1/<owner>/<repo>/pulls/<number>/reviews` — paginated PR
  reviews from `<owner>/<repo>/pulls-meta/<number>.json` (`cursor`,
  `limit` default `50`, max `100`).
- `GET /api/v1/<owner>/<repo>/pulls/<number>/checks` — paginated
  head-SHA-bound check summaries from `<owner>/<repo>/pulls-meta/<number>.json`
  (optional `head_sha` 7–40 hex prefix or full SHA, `cursor`, `limit`
  default `50`, max `100`; reports `head_sha_mismatch: true` with empty
  `checks` when `head_sha` does not match the mirrored `head_sha`). Exported
  by `../bin/export_pr_metadata.py`; full contract in
  [`../docs/PR-METADATA-API.md`](../docs/PR-METADATA-API.md).

## Operations

- Worker code deploys automatically from main when
  `infra/github-backup/rehost/worker/` changes. The wrapper calls the
  shared Cloudflare versions workflow, which stages at 0%, checks that
  `/version` reports the merge SHA, and records the commit. Roll back by
  dispatching `cf-worker-versions-release.yml` from main with
  `worker=fleet-git-rehost`, `operation=rollback`, and the version id.
- `worker/deploy.sh --dry-run` is available for local configuration
  validation; direct production deploys from that script are disabled.
- Publish once by hand (laptop, credentials via the wrapper):
  `../systemd/run-rehost.sh`, or one repo:
  `python3 ../bin/rehost_publish.py --repo developing-today/fleet`.
- Clone drill (the #8584 acceptance shape):
  `git clone https://git.security.cab/developing-today/fleet` and
  compare `git rev-parse HEAD` against the source repo's head.
- Rollback: redeploy the previous Worker version
  (`wrangler rollback` / versions flow) or delete the
  `git.security.cab` custom domain; the bucket contents are plain
  objects and the publisher regenerates them on the next run.

## Scheduled CI

The rehost Worker's `node --test` suites run in GitHub Actions via
[`.github/workflows/github-backup-tests.yml`](../../../.github/workflows/github-backup-tests.yml) (inventoried in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 4) daily at 04:47 UTC
(`47 4 * * *`) and on `workflow_dispatch` with a 20-minute timeout on
Node 24 (no `push` or `pull_request` triggers). The workflow asserts
all four suite files exist before running them:

- `infra/github-backup/rehost/worker/test/api.test.mjs`
- `infra/github-backup/rehost/worker/test/protocol.test.mjs`
- `infra/github-backup/rehost/worker/test/rehost-refs-packs.test.mjs`
- `infra/github-backup/rehost/worker/test/version.test.mjs`

Update [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (Surface 4) in the same pass
whenever this schedule or entrypoint changes.

# github-backup RUNBOOK

All commands are copy-paste. `$GB` = this directory in a checkout of
developing-today/code. On the laptop the checkout is `~/git/code`, so:

```sh
GB=~/git/code/infra/github-backup
ROOT=~/backups/github        # backup tree (config.json: backup_root)
```

Secrets are referenced BY NAME from Bitwarden Secrets Manager; source
`~/tools/bws-env.sh` in any shell that runs `bws` or `app_setup.py`.

---

## 1. Initial install (a machine that already has the tree)

```sh
cd ~/git/code && git pull
$GB/systemd/install-units.sh
systemctl --user list-timers 'github-backup-*'
```

## 2. Initial build of the tree (or rebuild from scratch)

```sh
mkdir -p $ROOT
python3 $GB/bin/reconcile.py        # writes plan.json, clones everything missing
python3 $GB/bin/manifest.py         # writes MANIFEST.json + FAMILIES.md
du -sh $ROOT
python3 -c "import json;print(json.load(open('$ROOT/MANIFEST.json'))['totals'])"
```

`reconcile.py` is resumable: re-running skips verified mirrors and only
clones what is missing. The clone pass is parallel (4 workers) and takes
hours on first run for the full estate (~850 mirrors).

Spot-verify a mirror end to end:

```sh
git -C $ROOT/dezren39/hatch-personal.git fsck
git clone $ROOT/dezren39/hatch-personal.git /tmp/restore-test && \
  git -C /tmp/restore-test log -1 --oneline
```

## 3. The GitHub App (one-time)

The App must be created by a human click (GitHub requires it); everything
after is scripted.

```sh
source ~/tools/bws-env.sh
# 1. deploy the Worker first (§5) and set GHB_WORKER_URL to its URL.
export GHB_WORKER_URL="https://developing-today-backup.<your-subdomain>.workers.dev"
# 2. store the Worker's URL + a drain bearer in Bitwarden (drainer reads them):
bws secret create github-app.backup-worker-url "$GHB_WORKER_URL" "$(bws project list | jq -r '.[0].id')"
python3 -c "import secrets;print(secrets.token_hex(32))"  # <- put this value in BOTH:
bws secret create github-app.backup-worker-bearer "<value>" "$(bws project list | jq -r '.[0].id')"  # Bitwarden (this name)
#    ...and the Worker:  wrangler secret put DRAIN_BEARER
# 3. print the App manifest + click path:
python3 $GB/bin/app_setup.py manifest
# 4. submit the manifest as dezren39 at https://github.com/settings/apps/new
#    (manifest flow). GitHub redirects with ?code=XXXX. Then:
python3 $GB/bin/app_setup.py convert XXXX     # credentials -> Bitwarden by name
python3 $GB/bin/app_setup.py webhook-secret   # webhook secret -> Bitwarden by name
# 5. set the SAME webhook secret on the App (GitHub UI). The Worker
#    side is set from Bitwarden by name during deploy (§5); to redo it
#    by hand: cd $GB/worker && wrangler secret put GITHUB_WEBHOOK_SECRET
```

### Installing the App on an owner (do per owner)

1. Open `https://github.com/settings/apps/developing-today-backup/installations`
   (for an org: `https://github.com/organizations/<ORG>/settings/apps/developing-today-backup/installations`).
2. Install on the account/org, repository access = **All repositories**
   (so next week's new repos are covered without a revisit).
3. Verify:

```sh
python3 $GB/bin/app_setup.py install-report
```

Owners where the user is only a member (NixOS, vertexinc) cannot install the
App — they stay sweep-only; that is expected and recorded in config.json.

## 4. Adding a new owner/org to the mirror set + sweep

```sh
# 1. config edit only — add the login to "owners" in:
$EDITOR $GB/config.json
# 2. commit + PR the config change (developing-today/code), merge, pull on laptop.
# 3. install the App on the new org (§3) if the user is an admin there.
# 4. pick up the new owner immediately instead of waiting for Sunday:
python3 $GB/bin/reconcile.py
```

A new giant fork appearing anywhere is NOT auto-cloned: the sweep lists
it under "pending Drew review" in `reconcile-*.md`. To approve one, add
it to `force_include` (with a reason) in config.json and re-run reconcile.

## 5. Worker releases and rollback

Changes under `infra/github-backup/worker/` on `main` trigger
`developing-today-backup-deploy.yml`. The shared release workflow runs
the Worker tests, uploads the merge commit with the required
`DRAIN_BEARER` and `GITHUB_WEBHOOK_SECRET` bindings, verifies those
bindings and the existing `GHB_EVENTS` namespace on the candidate,
stages the candidate at 0%, and checks that the version-overridden
`/version` response equals the merge SHA before promoting it. It then
checks the normal `/version` route and records the deployed commit in
`pm-stack/platform/workers.json`. This is the production release path;
do not use the local `just deploy-developing-today-backup` command for
routine releases.

Verified production release: Actions run [46943529961](https://github.com/developing-today/code/actions/runs/46943529961)
deployed `f16383638f51bf448b9236796ba765bd27651199`; live `/version` and
the `workers.json` record both report that SHA.

To roll back, open Actions → `cf-worker versions release`, select
`developing-today-backup`, choose `rollback`, and provide the full
version UUID. The workflow verifies the selected version retains both
secret bindings and the existing KV namespace before changing traffic.
It does not create, delete, or migrate storage or edit Worker routes.

The release job reads repository Actions secrets `BACKUP_WORKER_BEARER`
and `BACKUP_WEBHOOK_SECRET`, populated from the existing Bitwarden names
`github-app.backup-worker-bearer` and
`github-app.backup-webhook-secret`. It writes only the secret upload
file to the runner's temporary directory with mode 0600 and removes it
after the command completes. Cloudflare account and API credentials use
the repository's existing Actions secret names.

The TypeScript `cloudflare.config.ts` remains the `cf` config for the
same Worker; the existing `wrangler.toml` remains the source for this
plain-JavaScript Worker. Keep the worker name, compatibility date, and
KV namespace ID aligned in both configs.

First time only — the KV namespace the Worker binds:

```sh
cd $GB/worker
wrangler kv namespace create GHB_EVENTS   # paste the id into wrangler.toml
```

History: the Worker was first deployed 2026-10-31 as
`hatch-repo-backup-webhook` (bare wrangler) and renamed the same day
to `developing-today-backup` through this flow; the old Worker was
deleted after the rename was verified live.

## 6. Upgrade (machines)

```sh
cd ~/git/code && git pull
$GB/systemd/install-units.sh              # reinstalls units from the checkout
systemctl --user restart github-backup-drain.timer
```

## 7. Fresh-laptop reinstall

```sh
# prerequisites: gh auth login (as dezren39), ~/tools/bws-env.sh present,
# code cloned to ~/git/code, laptop timers pattern available.
GB=~/git/code/infra/github-backup
# Option A — copy the tree from the old machine (fast, keeps alternates valid
# only if paths are identical; the tree root must stay ~/backups/github):
rsync -a old-laptop:~/backups/github/ ~/backups/github/
# Option B — rebuild from GitHub (config + MANIFEST are the spec):
mkdir -p ~/backups/github
python3 $GB/bin/reconcile.py && python3 $GB/bin/manifest.py
# then:
$GB/systemd/install-units.sh
```

## 8. Restore from a mirror

Create and locally verify a cold bundle for a planned mirror:

```sh
python3 ~/git/code/infra/github-backup/bin/bundle_cold.py \
  --repo developing-today/code --root ~/backups/github
git clone ~/backups/github/cold-bundles/developing-today/code.bundle ./code-cold
```

The local command verifies the bundle in an empty repository and confirms the
restored HEAD matches the mirror before publishing the bundle. It writes only
to the local backup tree; use the separate uploader below for R2.

To upload one planned mirror to an existing R2 bucket, configure rclone's
`r2bak` remote using the runtime-only credentials pattern in
`nixos/home/atlas-backup.sh`, then run:

```sh
python3 ~/git/code/infra/github-backup/bin/bundle_r2.py \
  --repo developing-today/code --bucket supabase-backups \
  --root ~/backups/github
```

The uploader first completes the local empty-repository verification and
clone-HEAD comparison, then uploads with `rclone copyto`, downloads that exact
remote object with a second `rclone copyto`, and compares its SHA-256 against
the local bundle. The content-addressed key is under
`github-backup/cold-bundles/<owner>/<repo>/<head>-<sha256>.bundle`, so a newer
artifact does not replace an earlier one. A non-zero upload or read-back check
is a failed run. This command handles one repository only; the former daily
`github-backup-r2.timer` is retired in R2 -> Drive migration phase 2 and
omitted from `systemd/install-units.sh`. The hosted publisher
(`.github/workflows/github-backup-hosted-publisher.yml`; Drive only for cold bundles)
owns the four verified Drive cold bundles; `github-backup-drive.timer`
(daily `02:30` + `30m` randomized delay; see §14) is an explicit opt-in
laptop fallback gated behind `services.github-backup.driveFallback = true`
in `nixos/home/github-backup.nix` (off by default and not installed by
`systemd/install-units.sh`). If running a scheduled
bundle timer, a failed fleet repository makes the run fail; disable the
timer until the cause is fixed and a full run succeeds. This does not provide a freshness/lag status record or automatic
issue filing.

```sh
# normal repo:
git clone ~/backups/github/<owner>/<repo>.git ./<repo>
# cold/off-site copy of one repo (materializes alternates — safe to move):
git -C ~/backups/github/<owner>/<repo>.git bundle create /tmp/<repo>.bundle --all
git bundle verify /tmp/<repo>.bundle
git clone /tmp/<repo>.bundle ./<repo>
```

## 9. Synchronize a plain Git mirror

The plain mirror target for `OWNER/REPO` is the pre-created
`developing-today/<repo>-mirror` repository. Create it under the approved
organization before the first sync, then run:

```sh
python3 ~/git/code/infra/github-backup/bin/plain_mirror.py \
  --repo developing-today/code --root ~/backups/github
```

The command pushes all branches and tags from the valid local mirror, prunes
branches/tags removed from the source, then compares remote ref names and
object IDs with the local source. GitHub's reserved `refs/pull/*` namespace is
not pushed. It never creates or deletes a GitHub repository. The daily
`github-backup-mirror.timer` runs the four-repository synchronizer and fails
if any destination cannot be synced and verified. Install it with
`systemd/install-units.sh`; inspect or run it with:

```sh
systemctl --user list-timers github-backup-mirror.timer --no-pager
systemctl --user start github-backup-mirror.service
systemctl --user status github-backup-mirror.service --no-pager
```

## 10. Disaster recovery (tree lost, GitHub intact)

Config (this repo) + Bitwarden are the only inputs. §7 Option B rebuilds
the entire tree; MANIFEST.json regenerates at the end. Exclusions and
gaps in config.json reproduce exactly the intended non-coverage.

MANIFEST.json is trustworthy as the DR record because of the system
contract in `../README.md` ("a mirror is what it can prove", design
#3282): a mirror is only reported `mirrored` when its HEAD resolves,
every generated-state file is written atomically with a last-good
copy, and a failed owner's repos stay planned rather than silently
dropping out of the manifest. Read that section before treating any
status surface here as coverage.

## 11. Health checks

```sh
systemctl --user list-timers 'github-backup-*'
tail -20 ~/backups/github/fetch.log
ls ~/backups/github/reconcile-*.md | tail -3
python3 $GB/bin/manifest.py   # refresh totals after any manual change
gh api rate_limit --jq '.resources.core'   # personal-token pool (sweep)
python3 $GB/bin/app_setup.py install-report  # App installations
```

## 12. Five-copy freshness probe (#8584)

**Status:** retired on the laptop — `systemd/install-units.sh` explicitly
omits `github-backup-freshness.timer` (do not install or re-enable it;
the local probe expects the retired R2/D1 backups). Active hosted
freshness verification and missed-run alerting run through
`.github/workflows/github-backup-hosted-freshness.yml` and
`.github/workflows/github-backup-hosted-watchdog.yml` (§14).

Historically, `github-backup-freshness.timer` (daily `04:10:00` + `30m` randomized delay, after the copy
jobs) runs `bin/freshness_probe.py` via `systemd/run-freshness.sh`. The
probe verifies all five #8584 copies — the Turso→D1 export (via the D1
export meta record), the D1 copy (same record: the export succeeds
only after D1 read-back counts match), the plain mirrors and the R2
bundles (HEAD equality against the local backup mirrors), and the
Cloudflare rehost (HEAD equality between the rehost Worker's live
advertisement and the local mirror — see §13) — rewrites
`~/backups/github/freshness-status.json`, and judges it with
`bin/freshness_readout.py`. A copy behind its 26h target keeps exactly
one alert issue open in developing-today/code (title prefix
`Backup freshness:`); the probe updates it while copies stay behind
and closes it on recovery. A failed check never refreshes a copy's
stamp: the previous `last_success` carries forward and ages out.

Read the current state at any time:

```sh
python3 $GB/bin/freshness_readout.py --status-json ~/backups/github/freshness-status.json
```

## 13. Cloudflare rehost (Workers + R2 smart-HTTP, #8584)

The rehost copy: `git clone https://git.security.cab/<owner>/<repo>`
served by the `fleet-git-rehost` Worker from pre-generated packs in
the `fleet-git-rehost` R2 bucket. Design and protocol notes:
`infra/github-backup/rehost/README.md`; the surface decision record
is in `docs/CLOUDFLARE-REHOST-EVALUATION.md`.

```sh
# Publish all four fleet repos now (or wait for the 03:20 + 30m delay timer):
$GB/systemd/run-rehost.sh
# Publish one repo by hand (r2bak rclone remote must be configured):
python3 $GB/bin/rehost_publish.py --repo developing-today/fleet

# Worker code releases automatically from main when
# infra/github-backup/rehost/worker/ changes. To roll back, dispatch
# cf-worker-versions-release.yml on main with worker=fleet-git-rehost,
# operation=rollback, and the existing Worker version id.
# Local configuration validation only (no production deploy):
$GB/rehost/worker/deploy.sh --dry-run

# Clone drill — HEAD must equal the source repo's head:
git clone https://git.security.cab/developing-today/fleet /tmp/rehost-drill
git -C /tmp/rehost-drill rev-parse HEAD
```

The publish is verified in-band: the pack is read back from R2 and
SHA-256-compared, then refs.json is uploaded last and byte-compared;
a failed publish leaves the previous generation serving. The hosted
four-leg freshness probe (§12, `hosted_freshness.py`) checks this copy
by comparing the live advertisement's HEAD at `git.security.cab` against
each source repo's GitHub default-branch head within the leg's SLO.

## 14. Scheduled timers and hosted workflows

All `github-backup` laptop user systemd timers (`infra/github-backup/systemd/*.timer`) and hosted GitHub Actions schedules are inventoried in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md):

| Schedule                                     | Surface             | Cadence / Trigger                                                        | Role                                                                                                                             |
| -------------------------------------------- | ------------------- | ------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- |
| `github-backup-drain.timer`                  | laptop user systemd | `OnCalendar=*:0/5`, `OnBootSec=3min`, `Persistent=true`                  | Drain webhook queue into local mirrors                                                                                           |
| `github-backup-fetch.timer`                  | laptop user systemd | `OnCalendar=daily`, `RandomizedDelaySec=30m`, `Persistent=true`          | Daily full mirror fetch                                                                                                          |
| `github-backup-r2.timer`                     | laptop user systemd | `OnCalendar=*-*-* 01:30:00`, `RandomizedDelaySec=30m`, `Persistent=true` | Retired in R2 -> Drive migration phase 2 (`#8584`; omitted from `install-units.sh`; hosted publisher owns Drive bundles)         |
| `github-backup-mirror.timer`                 | laptop user systemd | `OnCalendar=*-*-* 02:15:00`, `RandomizedDelaySec=30m`, `Persistent=true` | Daily plain Git mirror sync (`#8584`)                                                                                            |
| `github-backup-drive.timer`                  | laptop user systemd | `OnCalendar=*-*-* 02:30:00`, `RandomizedDelaySec=30m`, `Persistent=true` | Opt-in laptop Drive fallback (`services.github-backup.driveFallback = true` in `nixos/home/github-backup.nix`; off by default)   |
| `github-backup-rehost.timer`                 | laptop user systemd | `OnCalendar=*-*-* 03:20:00`, `RandomizedDelaySec=30m`, `Persistent=true` | Daily Cloudflare rehost pack publish (`#8584`)                                                                                   |
| `github-backup-freshness.timer`              | laptop user systemd | `OnCalendar=*-*-* 04:10:00`, `RandomizedDelaySec=30m`, `Persistent=true` | Retired local five-copy probe (`#8584`; omitted from `install-units.sh`, expects retired R2/D1 backups)                          |
| `github-backup-reconcile.timer`              | laptop user systemd | `OnCalendar=weekly`, `RandomizedDelaySec=2h`, `Persistent=true`          | Weekly estate plan & clone reconciliation                                                                                        |
| `github-backup-hosted-publisher.yml`         | GitHub Actions      | `17 4 * * *` (daily 04:17 UTC) + `workflow_dispatch`                     | Hosted mirror/Drive/rehost publish & live clone verification (`#15000`; Drive only for cold bundles)                             |
| `github-backup-tests.yml`                    | GitHub Actions      | `47 4 * * *` (daily 04:47 UTC) + `workflow_dispatch`                     | Nightly `infra/github-backup` regression tests (`#17379`)                                                                        |
| `github-backup-hosted-freshness.yml`         | GitHub Actions      | `17 5 * * *` (daily 05:17 UTC) + `workflow_dispatch`                     | Hosted four-leg freshness probe & private Drive heartbeat (`#15001`)                                                             |
| `github-backup-hosted-watchdog.yml`          | GitHub Actions      | `23 */6 * * *` (every 6h :23 UTC) + `workflow_dispatch`                  | Missed-run watchdog over the hosted freshness private Drive heartbeat (temporary read-only `--r2-fallback`, `#15001`)            |
| `github-backup-archive-developing-today.yml` | GitHub Actions      | `47 5 * * 1` (weekly Mon 05:47 UTC) + `workflow_dispatch`                | Archive caller for owner developing-today (fleet reusable workflow); cron owned by the manager — MANAGED SCHEDULE banners (§15)  |
| `github-backup-manager.yml`                  | GitHub Actions      | `23 7 * * 1` (weekly Mon 07:23 UTC) + `workflow_dispatch`                | Manager weekly check: green-run verdict per enabled owner, posted to the standing tracking issue (§15)                           |
| `github-backup-rehost-sync.yml`              | GitHub Actions      | `workflow_dispatch` only (no cron)                                       | Event-driven coalesced single-repo Cloudflare R2 rehost sync for the 4 allowlisted fleet repos (`#32234` Phase 2 / F12)          |
| `github-backup-cold-bundle-drive-repair.yml` | GitHub Actions      | `workflow_dispatch` only (`main`, no cron)                               | Manual repair copying the allowlisted historical Code bundle gap to private Drive (shares `github-backup-hosted-publisher` lock) |

## 15. The manager — hosted archive schedules (#34346)

The estate-wide hosted backup (design #34346) inverts the laptop
model: org/user repos "just push" — each owner has ONE caller workflow
in its designated home repo that calls the reusable archive workflow
in dezren39/fleet (`github-backup-archive.yml`). All cleaning,
scheduling, and verification lives in the **manager**, here in
`infra/github-backup/`:

- **Schedule store:** `infra/github-backup/schedules.json` — one entry
  per owner from `config.json`: `home_repo`, `workflow_file`, `cron`,
  `enabled`, `notes`. `config.json` stays the policy source (owners,
  tier rules, exclusions); the store owns _when and where each owner
  runs_. Owners are staggered across the week on purpose.
- **The banner rule:** the cron line in every caller sits between
  MANAGED SCHEDULE banners (verbatim block in #34346 §3, blank lines
  around the cron line). **Schedules change only through the
  manager** — never edit a caller's cron directly; a direct edit is
  overwritten by the next manager apply and flagged by the weekly
  check.
- **Apply:** the single sanctioned schedule-change path is

  ```sh
  python3 $GB/bin/manager_apply.py --owner <owner> --cron "<cron>"
  ```

  It fetches the caller file from the home repo via the contents API,
  replaces only the cron line between the banners (failing loudly if
  the banners are absent), commits it back through the contents API
  with a message naming the manager, and updates `schedules.json`
  locally — the store update itself lands via a normal PR against
  developing-today/code. `--dry-run` prints both diffs and touches
  nothing.

- **Weekly check:** `.github/workflows/github-backup-manager.yml`
  (Monday 07:23 UTC, after the developing-today caller's 05:47 slot,
  plus `workflow_dispatch`) runs `bin/manager_check.py`. For every
  enabled owner it queries the home repo's caller-workflow runs over
  the past 7 days; green = at least one completed run with conclusion
  `success`. The full report is posted as one comment per run on the
  standing tracking issue **`[github-backup] manager weekly
fleet-network check`** in developing-today/code and uploaded as a
  run artifact; the workflow run itself fails when any enabled owner
  is not green. Disabled owners are listed as not-yet-installed —
  the honest baseline until their rollout wave lands.
- **Retirement gate:** the laptop timers (§14) retire only when the
  weekly check shows green for every enabled owner (#34346 §5). Until
  then they stay as they are.

Adding an owner to the hosted backup: install the caller in the
owner's home repo (banner block included, staggered slot), flip the
owner's store entry to `enabled: true` with its `home_repo`,
`workflow_file`, and `cron` via PR, and register the caller in
`doc/fleet-schedule-registry.md` in the same PR.

### Private Drive heartbeat cutover

The hosted freshness probe writes one heartbeat to the existing private Drive backup
tree (`github-backup/hosted-freshness-heartbeat.json`) and compares a full readback.
The watchdog reads Drive first without consulting the probe's Actions status. The
explicit `--r2-fallback` is read-only and applies only when Drive says the object
does not exist; permission and transport errors fail the watchdog instead of
opening a false missed-probe alert. No heartbeat is written to R2 after cutover.

Before deleting the old R2 heartbeat, verify a production probe logs a
successful Drive readback and the next watchdog reads that run from Drive. Then
remove `--r2-fallback` and the associated legacy credentials from the watchdog.
This does not affect the separate live `fleet-git-rehost` R2 bucket.

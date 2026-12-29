# Bringing up a fresh Muse sandbox

`bootstrap.sh` rebuilds a Muse sandbox from nothing: the old one's tools,
config and laptop link come back, and the fleet binary is the current
static build with the `bridge` verb (see `doc/agents/fleet-command-channel.md`).

## Credentials for a new lane

For a new Muse lane, use the [one-time handoff](handoff/README.md). The
generator prompts privately for both the BWS access token and the 1Password
service-account token, then prints a 15-minute single-use URL. The URL carries
only an opaque claim code; the credentials are encrypted in the Worker and
returned once over HTTPS. Never paste the credential values into the agent
prompt.

## Scheduled CI for the handoff Worker

The handoff Worker test workflow ([`.github/workflows/muse-handoff-worker-tests.yml`](../../.github/workflows/muse-handoff-worker-tests.yml),
inventoried in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) Surface 4) runs daily at 06:13 UTC
(`13 6 * * *`) and on `workflow_dispatch` with a 10-minute timeout (no `push` or
`pull_request` triggers). It asserts each file exists and runs the three hermetic
`node:test` suites with Node 24:

- `scripts/muse/handoff/worker/release-contract.test.mjs`
- `scripts/muse/handoff/worker/version.test.mjs`
- `scripts/muse/handoff/worker/workflow-guards.test.mjs`

Update [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4) in the same pass whenever the
workflow schedule or entrypoint changes.

The standalone legacy bootstrap still accepts a BWS token by hidden prompt or
stdin. It also accepts `OP_SERVICE_ACCOUNT_TOKEN`, stores it in
`~/.config/op/service-account-token` with mode 0600, and restores
`op` from the existing tool backup.

## Run it on the fresh box

```bash
curl -fsSL https://raw.githubusercontent.com/developing-today/code/main/scripts/muse/bootstrap.sh -o bootstrap.sh
bash bootstrap.sh
```

It asks once for the token (hidden). To pipe it instead:
`printf '%s' "$TOKEN" | bash bootstrap.sh`. Re-running is safe; each phase
skips what is done. `bash bootstrap.sh --help` lists the phases;
`--only tools,token` or `--skip restore` pick a subset, `--all` also
restores `~/git` and `~/agents` (large, normally re-cloned on demand).

## After a sandbox restart

Only `/home/hatch` survives a recycle; `/`, `/etc` and every process are
gone. Run the script with `HOME=/home/hatch` (it warns otherwise) so the
tools, token, tailnet state and fleet all land there. The `persist` phase
saves a copy of the script as `~/tools/muse-bootstrap.sh`, writes
`~/tools/muse-boot.sh`, and hooks it into the top of `~/tools/init.sh`,
which already runs on every boot. When present beside the script, it also
installs `scripts/fleet/op-bws-reconcile/seat-init.sh` as
`~/tools/op-bws-reconcile-seat-init.sh` (invoked from `~/tools/muse-boot.sh`
with a 3600s timeout; registered as `op-bws-reconcile-seat-init` in
`doc/fleet-schedule-registry.md`, #17142) and installs `pkgs/deploy/restore.py`
as `~/tools/deploy-restore.py` hooked into `~/tools/init.sh` to re-link
activated deploy-target systemd units such as `quota-recorder.timer` after a
recycle (#5770). Each boot then restarts `tailscaled` from its saved state
(no new auth key, same "muse" node) and keeps fleet linked; it takes about a
second when everything is already up. Log: `~/logs/muse-boot.log`.

To add this to a box set up before the `persist` phase existed:

```bash
curl -fsSL https://raw.githubusercontent.com/developing-today/code/main/scripts/muse/bootstrap.sh -o bootstrap.sh
HOME=/home/hatch bash bootstrap.sh --only tools,tailnet,fleet,persist
```

Needs `curl`, `tar`, `python3` and `sha256sum` on an x86_64 Linux box.
Root or passwordless sudo is used when present (kernel tailnet, `init.sh`)
and not required otherwise (userspace tailnet).

## Where things come from

| Piece                                      | Source                                                                                                         |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `fleet`                                    | GitHub release `fleet-static-<rev>` on this repo, asset `fleet-x86_64-linux-musl` (`nix build .#fleet-static`) |
| `bws`, `restic`, `tailscale`, `tailscaled` | upstream releases, pinned by version, artifact URL and sha256 in `pinned-binaries.tsv`                         |
| `~/.config`                                | restic repo `restic-sandbox-config` in R2                                                                      |
| `~/tools`, dotfiles, the rest of home      | restic repo `restic-sandbox-home` (one snapshot per top-level entry; latest of each)                           |
| tailnet                                    | `tailscale.auth-key`, joins as `muse`                                                                          |

Non-Fleet pins have one source: [`pinned-binaries.tsv`](pinned-binaries.tsv).
The `tools` phase uses the table beside the script when present. A standalone
curl-downloaded script instead fetches the canonical table from
`https://raw.githubusercontent.com/developing-today/code/main/scripts/muse/pinned-binaries.tsv`
into a temporary file. No sibling helper script is required. Help and non-tools
phases (including the persisted `--only tailnet,fleet` boot hook) never read or
fetch the table. Missing, duplicate or invalid required pins fail before any
artifact download; there are no hardcoded non-Fleet fallback pins.

To change a non-Fleet pin, edit the table in a reviewed PR, keeping the
`tailscale`/`tailscaled` artifact, version, checksum and format identical.
The installer verifies downloaded archive checksums and preserves its existing
skip-if-installed behavior; this is not a live-upgrade or service-restart hook.
Fleet retains its separate release pin and environment overrides below.

The read-only drift report can include the pending candidate from a stage made
by `pinned-binaries.sh --stage`:

```bash
scripts/muse/pinned-binaries.sh --report --stage-dir "$STAGE_DIR"
```

Each line keeps `pin`, `running`, and installed `status`, and adds
`pending=<reported-version|none>` plus `pending_status`. A `pin-match` means
the staged executable reports the table's pin; `mismatch`, `missing`, and
`unreadable` remain visible rather than being presented as a ready candidate.
Without `--stage-dir`, the report says `pending_status=not-checked`. The report
only reads the selected stage and invokes its version argument; it does not
re-download, re-check the archive checksum, publish, or install. The checksum
and staged-version verification happened when `--stage` created the directory.

## Publishing a new fleet build for Muse

On a host with Nix and `gh` logged in to this repo:

```bash
scripts/muse/publish-fleet.sh            # builds .#fleet-static at origin/main and uploads it
```

It prints the tag and sha256; update `FLEET_URL`/`FLEET_SHA256` in
`bootstrap.sh` in the same PR (or pass both as environment variables for
a one-off run).

Publishing is also automated (#14999):
[`.github/workflows/fleet-static-release.yml`](../../.github/workflows/fleet-static-release.yml) (inventoried in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) Surface 4) runs the same script from
GitHub Actions on a daily schedule (`41 5 * * *`, 05:41 UTC) and on
`workflow_dispatch`, skipping the build when the target revision's
release already exists — so the newest fetchable release tracks
current main without an operator remembering the manual step.

## Keeping a seat's fleet binary current

```bash
scripts/muse/fleet-binary-keeper.sh              # defer on drift (no hooks configured)
scripts/muse/fleet-binary-keeper.sh --check-only # report drift only
```

The keeper compares the installed binary's sha256 (default target
`~/tools/fleet`) against the `.sha256` asset of the newest
`fleet-static-*` release. On drift it downloads the release asset,
verifies it against the published sum, and only then replaces the
target; a failed verification never touches the installed binary.

On actual drift the keeper now **fails closed by default**: without both
gate hooks it does not swap. It records `pending=<tag>` and
`status=deferred-health` (or `deferred-window` / `deferred-refresh`), exits
4, and leaves the target and any existing `<target>.keeper-prev` untouched.
A match and `--check-only` never run the hooks.

Gate hooks (both optional flags, each read-only and bounded by a
10-second `timeout`, failing closed on timeout or unavailable `timeout`/`python3`):

| Flag                            | Contract                                                                                                                                                                                                                              |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--broker-health-command <cmd>` | Runs under `bash -c`. Stdout must be a JSON object with an actual boolean `"refreshing": false`. `true` -> `deferred-refresh`; missing, failed, malformed, non-object, string `"false"`, `null` or other values -> `deferred-health`. |
| `--safe-window-command <cmd>`   | Runs under `bash -c`; exit 0 permits the swap, anything else -> `deferred-window`. Evaluated only after the broker hook permits.                                                                                                      |

Both hooks receive `KEEPER_TARGET` (the installed target path), like
`--health-command`. They must only observe state: do not start a refresh,
request credentials, mutate services or detach children. Stderr is ignored;
the broker command must exit 0 even when reporting `refreshing: true`.
The timeout uses a further 2-second kill grace; do not evade its process
group. All value options accept `--option value` or `--option=value`,
reject empty values and duplicates, and reject unknown arguments before
any subprocess or write. For values beginning with `-`, use equals syntax.

On drift, the keeper nonblockingly acquires the shared transition lock
`$HOME/tools/.muse-binary-transition.lock` (override with
`FLEET_BINARY_TRANSITION_LOCK_FILE`) before running either gate, and holds it
through post-swap health. The secrets broker uses the same path when admitting
both background and manual refreshes; while the keeper holds it, a refresh is
refused before `refreshing` becomes true. If a refresh owns the lock, the
keeper records `deferred-refresh` and leaves the target and prior binary
untouched. The point-in-time health response remains useful for status, but
the shared lock—not a stale `refreshing: false` answer—closes the admission
race. Match and `--check-only` do not take the lock.

After an allowed swap, the old binary is retained at `<target>.keeper-prev`;
post-swap health failure restores it (exit 1). This change installs no
live binary, service, or schedule changes.

Every run appends one line to
`~/.local/state/fleet/fleet-binary-keeper.log` (matches included), so
a keeper that silently stopped running is visible in the log's
timestamps, and atomically writes one census-readable state line to
`~/.local/state/fleet/fleet-binary-keeper.state` (override with
`--state-file`) for the drift census (#14134, #18344). Run it every 15 minutes from cron or a systemd timer —
that is the alignment-standard cadence, and it is what makes a
bootstrap pin reinstalling a stale binary at boot a 15-minute
condition instead of a permanent one.

## Enrolling another Muse lane

Use [handoff/README.md](handoff/README.md) to deploy the single-use handoff
Worker and mint a link for the new lane. The copy-ready agent prompt is
[handoff/PROMPT.md](handoff/PROMPT.md). Report failures and script repairs in
[feedback/](feedback/README.md), then send the resulting branch or PR and
non-secret diagnostics back through the fleet bridge.

## Vendored seat scripts (#14127)

`init.sh`, `init-ensure.sh`, and `nix-keeper-check.py` in this directory are the canonical,
tracked copies of the sandbox seat's installed `~/tools/` scripts,
vendored from the seat itself (htch-runtime) so a fresh seat can be
rebuilt from the repo. Run `check-seat-scripts.sh` to verify the
installed copies match the tracked ones (sha256) and that the
hard-won fix markers are still present: flock fd closed in spawned
children, the broker proxy-env leg, the secrets-broker leg, and the
gh -> fleet-gh shim leg and the Nix checker leg in `init-ensure.sh`.

### Nix keeper durability (#12752)

Install the tracked `nix-keeper-check.py` alongside `init-ensure.sh` in
`~/tools/` (run as root, like the existing bootstrap). The ensure invokes
it before its warm boot-marker return, under a separate flock. A missing
checker or failed assertion emits a loud `FAILED` token without preventing
later bootstrap work. This does not install a new timer or schedule.

The checker delegates missing `/nix` and wrapper restoration to the existing
seat-local `nix-ensure.sh` and `install-nix-wrapper.sh`. It then checks the
whole nixbld traversal chain in ancestor-first order and the shim's read
permission, using both Linux ACL xattrs and a child with nixbld credentials.
Only a missing named-group entry plus confirmed functional denial permits
an additive repair. Existing ACL entries and effective rights survive;
the mask only gains the required nixbld bits. If widening would reactivate
another principal's masked rights, repair is refused. Malformed ACLs, wrong existing permissions, symlinks,
identity mismatches, and inconclusive probes are refused, not overwritten.

Store checking opens SQLite read-only and compares `ValidPaths` with
`~/.local/state/fleet/nix-validpaths.max`. A count more than 25% below the
high-water mark emits `nix-store-collapse-FAILED`; the database is never
repaired, restored, or pruned. This is a collapse tripwire, not proof that
every output survives. After an intentional large GC, explicitly remove
the watermark to re-seed it. Busy databases report a skipped check, not a
healthy verdict. DB mtime predating boot alone is not rollback evidence.

Focused fixtures: `python3 -I scripts/muse/test_nix_keeper.py`.
Deployment and a firsthand post-recycle run proving ACL restoration remain
necessary; these tracked assertions do not explain or fix the platform's
original snapshot-scope rollback.

The other names from the #14127 audit are not separate files:
`felix-ensure.sh`, `fleet-routes-ensure.sh` and
`fleet-proxy-ensure.sh` were consolidated into `init-ensure.sh`
(broker + gh ensures with fallbacks), and `muse-boot.sh` is
generated by `bootstrap.sh` (persist phase) — reconciled there, not
duplicated.

### Drive restore verification

When a seat's two encrypted Restic repositories have been seeded on private
Google Drive, install rclone and provision a read-only `hatch-drive` remote
in an owner-only mode 0600 config outside the backup. Set
`HATCH_BACKUP_BACKEND=drive`, `HATCH_BACKUP_RCLONE_CONFIG` to its absolute path,
and `HATCH_BACKUP_DRIVE_ROOT` to the seat's relative folder (for example
`Cloud/backups/hatch/muse`). Use the same two Restic passwords from
Bitwarden as before. A fresh sandbox still needs the scoped rclone credential
and binary provisioned before using the Drive restore phase.

For rehearsal supply a throwaway HOME other than `/home/hatch`: run
`bootstrap.sh --only restore --all` with a valid vault token and the
prerequisite binaries available in PATH. The script restores below
`$HOME/restore`, checks both repositories before restoring, and reports an
incomplete Drive restore as an error. It does not silently read R2. Compare
the recovered data and newest snapshot receipts for each individual Muse seat
before making Drive the production default or retiring R2.

#### One-time missing Hatch config snapshots

`hatch_config_drive_delta.py` handles only the two exact, operator-selected
`/home/hatch/.config` snapshots absent from the existing private December 21
migration repository. Check the folder ACL and obtain each repository ID and
the full current source snapshot IDs from read-only Restic metadata. Supply
the source read credential and both Restic passwords in the environment
(`AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `RESTIC_FROM_PASSWORD`,
`RESTIC_PASSWORD`) and the established writer-scoped `backupdrive` remote.
Never print or pass credentials as shell arguments.

Run the default read-only plan first with `--source-repo-id`,
`--target-repo-id`, and one or two `--snapshot` flags. It rejects wrong
repositories, non-config paths, or an aggregate restored-size estimate over
256 MiB. This is not an exact wire-byte cap: independent Restic repositories
may not share chunking and selected snapshots can require a full read. Add
`--execute` only once the identified transfer is approved. Copy processes
only missing snapshots, skips the R2 read lock (keep source pruning paused
during copy), uses the Drive append lock, and does not initialize, synchronize or prune either
repo, and verifies the destination tree and snapshot linkage while retaining
all previous Drive snapshots. Treat a successful tree readback as metadata
and integrity evidence, not a full restore rehearsal; nothing in this command
deletes R2 or proves coverage of the home and OpenCode repositories.

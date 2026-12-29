# Worktree janitor

Recurring, policy-driven janitor for aging fleet worktrees under
`~/git/fleet` on the laptop (code issue #6884). It replaces the one-off
manual passes (2026-11-07 sweep; 2026-11-10/11 cleanup pass) that only
ran after disk-full events. The `target/`-dir half of #6884's policy is
the cargo-target-janitor's job (`infra/cargo-target-janitor`, hourly)
and is out of scope here.

## Policy (the user, 2026-11-07, as corrected twice on #6884)

The corrections on the issue thread are binding and supersede the
issue body's original text:

- **Age gate: 4 hours.** Nothing younger than 4 hours is ever
  touched — the user's correction supersedes the body's 48h figure.
- **Clean worktrees** are removed only when the provably-safe gate
  from the 2026-11-10/11 pass holds in full, re-verified immediately
  before removal: clean (`git status` empty incl. untracked), HEAD an
  ancestor of `origin/main`, zero commits absent from every origin
  ref, no live process with cwd inside, last commit and tree mtime
  both ≥ 4h old. Removal is plain `git worktree remove` — never
  `--force`, never `rm`. Vanished registrations are cleared with
  `git worktree prune`.
- **Aging dirty worktrees** follow the user's mechanism: commit ALL
  changes, push upstream under the worktree's **own branch name**,
  verify the push landed (`ls-remote` == HEAD), only then remove.
  There are **no `archive/*` branches** (an assistant invention,
  revoked on the issue) and **no local-preservation tier** (a copy on
  the same laptop is not permanence). If the push cannot happen or
  cannot be verified, the worktree is not removed.
- **Detached dirty worktrees are kept**: they have no branch to push
  under, and the janitor invents no branch.
- Locked worktrees, worktrees containing submodules, primaries, and
  anything outside `~/git/fleet` are always kept. Every keep carries
  its reason in the report.

## Usage

```bash
worktree-janitor                 # dry-run report (default): decides, removes nothing
worktree-janitor --apply         # execute the decisions
worktree-janitor --json          # machine-readable report
worktree-janitor --fleet-root DIR --min-age-hours 4 --no-fetch
```

Primaries are discovered from the `.git` files of the fleet root's
entries; each primary is fetched once per run (unless `--no-fetch`)
so the ancestor / on-origin checks read fresh refs.

## Schedule

[`systemd/worktree-janitor.timer`](systemd/worktree-janitor.timer) (user systemd,
every 6 hours at `OnCalendar=*-*-* 01,07,13,19:23:00` +
`RandomizedDelaySec=10m`, `Persistent=true`, triggering
[`systemd/worktree-janitor.service`](systemd/worktree-janitor.service)) via
[`systemd/install-units.sh`](systemd/install-units.sh), which installs the
script as `~/.local/bin/worktree-janitor` and enables the timer — the same
shape as the cargo-target-janitor. Registered in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(**Surface 2b**).

## Whole-machine inventory (report-only)

The janitor above only sees `~/git/fleet`. `bin/worktree_inventory.py`
answers the machine-wide question — every worktree, every primary,
every large data store, with sizes — and writes a JSON index plus a
Markdown report to `~/.local/state/worktree-janitor/`:

```bash
worktree-inventory                 # full scan; report-only, deletes nothing
worktree-inventory --no-fetch      # verdicts against local refs as-is
worktree-inventory --out /path/inventory.json --report /path/report.md
```

Each worktree row carries the janitor's own facts (branch, HEAD,
dirty count, commits absent from origin, ancestor check, live-cwd,
last commit, newest mtime, allocated size) and a verdict in the
janitor's vocabulary: `safe_remove` only when the full #6884 gate
passes; `keep_dirty` / `keep_unpushed` / `keep_unmerged` /
`keep_active` / `keep_live` / `keep_locked` otherwise; primaries are
never removal candidates. A supervised removal pass consumes the
index and re-verifies the gate immediately before each
`git worktree remove` — the inventory itself removes nothing.

[`systemd/worktree-inventory.timer`](systemd/worktree-inventory.timer) (user
systemd, weekly at `OnCalendar=Sun *-*-* 05:41:00` + `RandomizedDelaySec=10m`,
`Persistent=true`, triggering
[`systemd/worktree-inventory.service`](systemd/worktree-inventory.service))
runs it weekly (report-only) so a disk-pressure event starts from the latest
report instead of a fresh `du` dig. Installed by
[`systemd/install-units.sh`](systemd/install-units.sh) alongside the janitor;
registered in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(**Surface 2b**).

## Disposition policy (where worktrees live and die)

- **Creation.** Fleet lane worktrees live under
  `~/git/fleet/<lane>-<slug>-<yyyymmdd>` — lane, subject, and date in
  the name, so owner and age are readable from the path. Tool-owned
  forests stay in their tool's root (opencode sessions under
  `~/.local/share/opencode/worktree`). One-off probes go in `~/tmp`
  and are treated as stale on sight. No worktrees directly in `$HOME`
  or inside another checkout's tree.
- **Reaping.** The worktree janitor reaps `~/git/fleet` on its 6h
  timer under the #6884 gate. Everywhere else, reaping is a
  supervised pass over the inventory index: `safe_remove` and
  `prune_registration` rows only, each re-verified at removal time,
  removed with plain `git worktree remove` — never `--force`, never
  `rm`. Dirty or unlanded worktrees are reported per item, never
  deleted; the janitor's commit-push-verify-then-remove mechanism
  (under the worktree's own branch name) is the only path that
  removes a dirty tree, and only under the fleet root.
- **Data stores.** A backup leg is deleted only with a verified
  second copy (for the R2→Drive migration, the manifest + verify
  records in `~/workspace/r2-migration/`). Live databases, primary
  checkouts, and sign-in surfaces (browser profiles) are never
  removal candidates, whatever the inventory says about their size.
- **When the disk fills.** Read the latest inventory report first;
  run `worktree-inventory` if it is older than the incident. The
  report names the class, size, and verdict of everything big —
  nobody should have to rediscover the disk by hand again.

## Tests

```bash
python3 infra/worktree-janitor/tests/test_worktree_janitor.py
python3 infra/worktree-janitor/tests/test_worktree_inventory.py
```

Gate-decision tests pin every clause above: dirty, unpushed,
non-ancestor, live-cwd, too-young (commit age and tree mtime),
locked, submodule, primary, outside-root, detached-dirty, and the
fully-gated removal case.

CI runs both suites nightly in
[`.github/workflows/worktree-janitor.yml`](../../.github/workflows/worktree-janitor.yml)
(`29 7 * * *`, daily 07:29 UTC, plus `workflow_dispatch`, `5 min` timeout),
tracked in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(**Surface 4**).

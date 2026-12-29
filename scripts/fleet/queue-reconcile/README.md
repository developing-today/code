# Queue coverage reconciliation (#7016)

The standing check that every open issue in a fleet repo holds a **live**
task in its own pilot queue.

## Why

Issues enter the fleet queue only when a creator-class lane files them
(file + enqueue in the same pass). Issues filed any other way — a work
lane filing a blocker mid-task, an audit lane, by hand, or predating the
queue (epics) — silently never get a queue item, so no lane ever
dispositions them. The 2026-11-07 reconciliation found 23 such issues
across the four repos; that day's import was a one-off. This is the
standing version of it.

## The rule (Drew's doctrine, 2026-11-07)

**Every open issue must hold a LIVE task — `queued`, `claimed`, `parked`
or `blocked` — in its own pilot queue.** A `done` task is not coverage
(done means triage or a landed slice, not a resolved issue), and neither
is a task in the `*-shadow` queue.

## How it works

Two halves, deliberately split:

| Half       | Where                                         | Why                                                                                                   |
| ---------- | --------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| The diff   | `POST /coverage` on the queue broker          | The broker reads live tasks from the fleet-queue D1 gateway and matches issue dedupe keys. Read-only. |
| The import | `check_coverage.py` via `fleet queue enqueue` | Packets go through the sanctioned, validating, dedupe-keyed path like every other task.               |

The dedupe key `repo-health:v1:triage:<repo>:issue:<n>` makes a re-run
idempotent by construction: an issue that already holds a live task is
never uncovered, and an enqueue that races another lane's import dedupes
onto the live row.

If the canonical key belongs only to a completed task, that terminal
row is not live coverage. The importer retries once with the queue's
supported `:dispatch:<8-hex>` suffix, derived from the check timestamp
and issue/PR identity. A simultaneous run with the same check timestamp
dedupes onto that live retry; a second terminal hit is reported as an
enqueue error rather than counted as covered.

**Open-PR coverage (#4951):** the broker diff only knows tasks, so
`check_coverage.py` additionally consults the repo's open PRs before
declaring an issue uncovered (branch `queue/<task>-<issue>-*`, a
closing keyword, or a trailing `(#n)` title reference). An issue with
an open fix PR is in-flight: no triage packet. With `--import` it gets
one merge-watch packet per PR (dedupe
`repo-health:v1:pr:<repo>:pr:<n>`) — the ~24h recheck that re-tests
mergibility, refreshes the branch, merges, or closes the PR with a
salvage note, instead of letting pr_opened work bit-rot. If several
open PRs cover one issue, each PR gets its own watch task.

**Ready-PR shepherd fallback (#12280):** the stale-PR warden is the
merge sweep, but it is one scheduled job — when its live job vanished
in the November 2026 environment recovery, ready PRs sat unmerged for
days while the schedule registry still listed the job enabled. The
reconciliation is the fallback that does not depend on it: the
`/coverage` call also carries the repo's open PR numbers, and the
broker answers which of them a **live** task names (the canonical
`repo-health:v1:pr:<repo>:pr:<n>` key shared by the warden and
merge-watch). With `--import`, any ready (non-draft) PR older than 6
hours with no live task naming it gets one `pr_shepherd` packet under
that same key, so the warden and this fallback share one live task per PR.
The packet's done rule: merged, or closed with a reason recorded. A PR
already receiving a merge-watch packet in the same run is not
double-filed.

**Verdict coverage (#12233 F2b):** the broker diff only knows tasks,
so `check_coverage.py` also reads the recorded verdict on an
`effort/l` or `effort/m` issue it would otherwise call uncovered.
When the issue's newest agent note is a triage verdict with a
recorded verdict token and a valid resume condition
(`resume=<slice_landed|dependency_closed|owner_decision>:<number>`),
the verdict note is the park record for the triage disposition: the
issue is covered and gets no new triage packet. The decision record
with the full rules is on #12233; `pm-stack/lane-guard/lane_guard.py
coverage` applies the same rules to a single issue.

An issue whose only remaining step is the owner's (a ratification, a
per-item pick, a shipped design kept open as a tracking home) parks on
`resume=owner_decision:<its own number>` (#18499). Nothing outside the
issue fulfils that condition, so it is released only by the freshness
rules: a human comment, or a label, commit or body change after the
verdict.

## Running it

```bash
# Report only (default) — writes a report, enqueues nothing
python3 scripts/fleet/queue-reconcile/check_coverage.py --observe

# Enqueue a triage packet for every uncovered issue
python3 scripts/fleet/queue-reconcile/check_coverage.py --import

# One repo, ad-hoc
python3 scripts/fleet/queue-reconcile/check_coverage.py --repo developing-today/code
```

Reports land in `~/.local/state/queue-reconcile/` (`latest.md` plus one
dated file per run).

Exit codes: `0` run completed, `2` configuration error, `3` a GitHub or
broker call failed. **A failure never reports as "0 uncovered"** — the
report names the failed repo in an ERRORS section.

## Schedule

[`systemd/queue-coverage-reconcile.service`](systemd/queue-coverage-reconcile.service) and
[`systemd/queue-coverage-reconcile.timer`](systemd/queue-coverage-reconcile.timer): hourly at `:41`
(`OnCalendar=*-*-* *:41:00`, `Persistent=true`, `RandomizedDelaySec=5m`;
tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md)). The service runs
**observe-only** until `import` is written
to `~/.config/queue-reconcile/mode` — the same two-step rollout the
sweeper's revalidator uses, so the first cycles can be reviewed before
anything is enqueued automatically.

On the AMD NixOS host, the hourly service and timer are declared by
[`nixos/home/queue-coverage-reconcile.nix`](../../../nixos/home/queue-coverage-reconcile.nix) and enabled from
[`nixos/hosts/default.nix`](../../../nixos/hosts/default.nix). The mode file remains the switch from
observe-only to import; the default first-run behavior enqueues nothing.

The AMD timer uses the Home Manager GitHub CLI package and disables
interactive prompts. For an enumeration timeout, check the generated
runner's PATH for gh-fleet and compare the four repository reads under
the systemd user account. Run the helper in an isolated directory with
`--observe` for a read-only check. Treat missing or partial pages as a
failed check. Keep the existing mode and schedule during diagnosis.

On a non-NixOS user system, the repo-shipped units can be installed
manually after review:

```bash
mkdir -p ~/.config/systemd/user
cp scripts/fleet/queue-reconcile/systemd/queue-coverage-reconcile.* ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now queue-coverage-reconcile.timer
```

## Tests

```bash
python3 -I scripts/fleet/queue-reconcile/test_check_coverage.py
```

Also run daily in CI inside [`.github/workflows/scripts-test.yml`](../../../.github/workflows/scripts-test.yml)
(`17 7 * * *` UTC + `workflow_dispatch`, #8028; tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 4).

Offline: `--fixture` replaces both the GitHub enumeration and the broker
call, and a stub `fleet` binary records enqueues, so no live access and
no queue mutation are needed.

The broker half is covered by the `turso_queue` unit tests in
`pkgs/fleet/crates/fleet-queue/src/turso_queue.rs` (parser cases plus two
`proptest` properties: canonical keys round-trip for every class and
dispatch suffix, and a key for another repo never matches; plus the
legacy repo-name aliases — `developing-today/opencode`,
`developing-today/openchamber`, `dezren39/nix` — matching their renamed
counterparts, and not crossing into a different repo).

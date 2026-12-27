# Conductor-silence heartbeat (`conductor-silence`)

Implements the watchdog criterion of code#15123: the fleet conductor
— stall detection / nudges / session recovery for non-lane sessions —
stopped completing cycles after 2026-11-24T04:25Z, and the silence
went unnoticed for ~33h because nothing watched the conductor. The
fleet-watchdog checks Muse cron jobs; the conductor was a laptop
OpenCode session series with **no schedule definition on any
surface** (verified on #15123: no job in the live scheduler, no
definition file), so no job-based watchdog could see it stop.

## What it does

`check_conductor.py` evaluates the age of the newest completed cycle
in the conductor's own cycle record. Since the hosted cutover
(code#16851) that record is the **hosted conductor door's cycle list**
(`GET /cycles` on the fleet-conductor-hosted Worker): every driver —
the hosted cron driver and any fallback claimant — records its
completed cycles in the same D1 `conductor_cycles` rows, so the door
is the one series every conductor writes to, and it stays readable
when any single seat, including the laptop, is down. Past the
threshold (default 2h — the bound set by #15123; at the hosted
driver's 15-minute cadence that is eight missed ticks) the conductor
is _silent_ and gets exactly one tracking issue — titled
`Conductor silence: fleet-conductor — …`, labelled `kind/bug`,
`source/ci-watch`, `priority/high` — filed in
`developing-today/code` and **updated, not duplicated**, on later
silent passes. Closing the issue re-arms the probe: a later silence
files a fresh one.

The probe never consults scheduler state (cron lists, OpenChamber
scheduledTasks, systemd timers) as evidence of health: the verified
cause of the 2026-11-24 silence is that no schedule existed at all,
so scheduler state is exactly the surface that read "nothing wrong".
Its only reads are the conductor's cycle record and the
tracking-issue search. The pre-cutover laptop log remains readable
via `--log-file` for archaeology; it is no longer the watched
series, because the laptop programme's cycles land in the door's
record once it claims through the door, and the log is unreachable
exactly when the laptop is.

## Running it

```bash
# Observe-only (default): print the verdict + planned action, write nothing.
# Reads the hosted door; the caller token comes from
# $FLEET_CONDUCTOR_TOKEN or ~/.config/fleet/conductor-door-token.
python3 check_conductor.py

# File/update the tracking issue
python3 check_conductor.py --apply

# The legacy laptop log (pre-#16851 series)
python3 check_conductor.py --log-file <path-to-conductor-log.md>

# Offline dry-run against a fixture (used by the tests)
python3 check_conductor.py --fixture fixture.json --now 2026-11-25T13:29:00Z
```

Output is one JSON document: the `source` read (`door` / `log` /
`fixture`), the `evaluation` (status, age, last cycle) and the
planned `actions` (`file` / `update` / `none`).

### Dispatch evidence (bounded observability slice of #16840)

The separate `dispatch_evidence` object is read-only, not a new health
verdict. It does not change silence actions, exit codes, schedules, or
runtime identity. It reports only the first `DOOR_CYCLES_LIMIT` (5) rows
returned by the existing door read (or `door_cycles` fixture), not the
entire history. `window: {"limit": 5, "rows": N}` makes that scope explicit.

- `latest_cycle`: newest row completed at or before `now`, with
  `cycle_id`, `driver`, `finished_at`, and `swept`/`dispatched`/`nudged`
  counts. Missing or invalid counts become null; booleans are not counts.
- `newest_measured`: newest such row with a nonnegative integer
  `dispatched` count, even when a newer hosted row has null counts.
  Future, incomplete, non-object, or unparseable-completion rows cannot
  supply measured dispatch. Selection uses completion time, not row order.
- `status: "measured"` means `newest_measured` exists. Zero means a
  measured cycle launched nothing; positive means reported launches,
  **not proof of an enrolled conductor identity**.
- `status: "unobserved"` means the readable bounded door window contains
  no measured dispatch. A fresh hosted/null cycle still has heartbeat
  `evaluation.status: "ok"` while dispatch is unobserved. Empty windows
  are unobserved too; this says nothing about older history.
- `status: "unavailable"` means a legacy timestamp fixture/log or a door
  read error cannot provide this evidence (`window` and cycle fields are
  null). It must not be mistaken for a readable but unobserved window.
- `identity.status` is always `"unavailable"`: this API supplies no
  verified enrollment evidence. Driver labels and free-text notes never
  establish identity. Notes are deliberately omitted from the summary.

This is evidence visibility only, not the identity-enrollment repair or
closure of #16840. No live dispatch or identity check is performed.

## Wiring

The shipped systemd user timer ([`systemd/conductor-silence.timer`](systemd/conductor-silence.timer):
`OnBootSec=5m`, `OnUnitActiveSec=30m`, `RandomizedDelaySec=30s`) runs
the probe every 30 minutes, so a silence surfaces within ~2.5h
(threshold + one tick) instead of 33h. It was installed on the laptop
on 2026-11-26 (PR #15161, apply mode; registered in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 2b). Re-installing or
installing on a fresh host is
`cp systemd/conductor-silence.{service,timer} ~/.config/systemd/user/`
plus `systemctl --user enable --now conductor-silence.timer`, and
installing the door caller token at
`~/.config/fleet/conductor-door-token` (0600; plaintext in Bitwarden
Secrets by the name `fleet.conductor-hosted-token` — the probe only
ever calls `GET /cycles` with it). The probe defaults to observe-only
until `~/.config/conductor-silence/mode` reads `apply`.

Repoint history: as installed 2026-11-26 (PR #15161) the probe read
the laptop-local `conductor-log.md`; the 2026-12-01 repoint
(code#16851) switched the watched series to the hosted door. The
laptop's installed copy and timer take the repoint the next time
the laptop syncs this repo and the unit is re-installed; until then
the laptop copy keeps watching the legacy log, which the hosted
cutover has made a stale series — the repoint is the fix for that,
not a duplicate watchdog.

## Behaviour on bad input

A completed pass exits 0 whatever it found: silence is a finding in
the output, not a probe failure. Every external call is bounded
(`GH_TIMEOUT_S` / `DOOR_TIMEOUT_S`, 60s). An unreachable or
misshaped door response — or a missing door token — is
`status: "error"`, never a silence verdict, so a down door files
nothing; the same holds for an unreadable `--log-file` log and for
a failed tracking read or write; any of them makes the exit 1, so
a wired-in step never reads a partial pass as clean (code#11468).
Widen `DEFAULT_THRESHOLD_HOURS` when the conductor's normal cycle
gap grows, rather than ignoring its alerts.

## Tests

```bash
python3 -m unittest test_check_conductor -v
```

Offline, fixture-driven: the actual #15123 silence (last cycle
2026-11-24T04:25Z) fires exactly one tracking issue, the verdict
already fires at the 2h threshold, a fresh cycle stays quiet, an
existing tracking issue is updated not duplicated, no-cycles fires,
threshold boundary, newest-cycle selection, future timestamps do not
mask a silence, log-text parsing, a missing log is an error — plus
the door source: row parsing (`finished_at` preferred,
`started_at` fallback, malformed rows skipped, non-list rejected),
door-shaped fixtures firing and staying quiet, and an unreachable
door or missing token as an error, never a verdict.

The #16840 tests name the bounded completed-row model as their oracle:
all permutations of null/zero/positive cycles must select the newest
completed and newest measured rows independently, with exact-integer
count checks, malformed/future/incomplete filtering, the inclusive `now`
boundary, window truncation, identity non-inference, and unavailable
legacy/error sources. Real-door routing is exercised with stubbed reads;
these are not live dispatch or enrollment acceptance tests.

Verification for lane `code-h` (2026-12-11): documentation and tests were
written first. Before implementation, the 18 existing tests passed and
the new cases failed with missing `dispatch_evidence` (29 subtest errors).
After implementation, the targeted lightweight offline Python check
passed all 28 tests in 3.444s:

```bash
python3 -I -m unittest discover -s scripts/fleet/conductor-silence -p test_check_conductor.py -v
```

This fixture-only local check was explicitly permitted for this slice;
no heavy build, remote test, live API read, schedule change, or runtime
mutation was performed.

In CI, `test_check_conductor.py` runs nightly inside
[`.github/workflows/scripts-test.yml`](../../../.github/workflows/scripts-test.yml)
(`17 7 * * *` UTC + `workflow_dispatch`, `#17716`; tracked in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 4).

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

## Wiring

The shipped systemd user timer (`systemd/`) runs the probe every
30 minutes, so a silence surfaces within ~2.5h (threshold + one
tick) instead of 33h. It is repo-shipped, **not yet installed**:
installing it is
`cp systemd/conductor-silence.{service,timer} ~/.config/systemd/user/`
plus `systemctl --user enable --now conductor-silence.timer`, and
installing the door caller token at
`~/.config/fleet/conductor-door-token` (0600; plaintext in Bitwarden
Secrets by the name `fleet.conductor-hosted-token` — the probe only
ever calls `GET /cycles` with it). The timer is registered in
`doc/fleet-schedule-registry.md` (Surface 2b) in the same pass, per
the registry's same-pass rule. The probe is observe-only until
`~/.config/conductor-silence/mode` reads `apply`.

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

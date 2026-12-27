# PM-stack health hooks (C3, issue #9571)

Failure-triggered, read-only troubleshoot + report hooks for two monitored
targets: `pm-stack-reachable` and `opencode-working`. Successor to the
disabled `opencode-session-minder` detection role — hooks, not a cron.

## Files

- `run.py` — shared runner. `--target {pm-stack-reachable,opencode-working}`.
- `pm-stack-reachable.sh`, `opencode-working.sh` — shell wrappers so any
  caller (systemd, lane, aggregator) can invoke uniformly.
- `test_run.py` — runner regression tests, including failure/recovery, the
  collector schema, deadline enforcement, and executable wrapper checks.

## Trigger

Primary trigger: `pm-stack/aggregator/scripts/stack-sentinel.ts` fires the
matching hook once when a 3-consecutive-failure transition is first observed,
and once again on recovery. Hook dispatch is persisted separately from alert
delivery retries, so an unavailable intake does not launch duplicate
diagnostics every 30 seconds. Secondary triggers invoke the wrappers
fire-and-forget with `--caller <id>`: the OpenCode claimant's cap step and
per-task `launch_one.py` launch when OpenCode sessions cannot be read
(`lane-launch`), and the aggregator's live source when the laptop's OpenCode
session map is unreachable on a tick (`aggregator-tick`). PM-stack surfaces
remain unwired.

## Incident records

Appended (JSONL) to `~/.local/state/pm-aggregator/health-hook-incidents.jsonl`
(override with `PM_HEALTH_HOOKS_INCIDENT_FILE`). Best-effort POST to the
alert throat (`$ALERTS_INTAKE_URL/api/alerts`) with the `stackHealth`
extension. Shape documented in
`doc/2026-11-20T00-46-00Z_design_c3-health-hooks/note.md`.

The runner enforces one shared 60-second deadline across probes,
subprocesses, credential lookup, and alert delivery. A later successful
probe writes an `up` record linked through `recoveryOf` to the open local
down incident.

## Probes are read-only

No probe mutates state. No state-changing remediation ships in this
component.

## Scheduled CI coverage

Nightly regression testing for `pm-stack/health-hooks` runs via [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml) and is tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4):

- [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml) runs nightly at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch` (no `push` or `pull_request` trigger; `test` job `timeout-minutes: 20`). It executes [`python3 -I pm-stack/health-hooks/test_run.py`](test_run.py).

Update [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4) in the same pass whenever this scheduled workflow cadence or test entrypoint changes.

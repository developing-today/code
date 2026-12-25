# Event drain (C2 — #9570, slices C2-S2 #17077, C2-S3 #17078)

The drain half of the C2 event pipeline. The github-ci Worker
(slice C2-S1, #15834) appends raw events and derived per-kind queue
rows to the fleet-queue `events` log and raises `drain-due:<kind>`
in `agent_watermarks` when a kind crosses its threshold. This
directory holds the runner that answers that signal, plus the Muse
detector that wakes Muse to run it.

Design record: `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(D2 cursor rules, D4 wake path, D5 drain actions).

## Pieces

- `drain_events.py` — the drain runner. For each due kind it reads
  the `events` rows past `drain:<kind>` up to the high water read
  at drain start, ensures a task minds each item via
  `fleet queue enqueue` (deduplicated per item; issue/PR keys are
  the coverage-reconcile importer's canonical keys, so the drain
  and the importer never create twin tasks), advances the cursor
  after each fully handled row, and clears `drain-due:<kind>` only
  after the cursor reaches the high water. A failed drain leaves
  the signal set and resumes from the last fully handled row. It
  makes no claim, merges nothing, and closes nothing. One report
  per drain includes the configured store endpoint identity (scheme,
  host, and the known `/db/fleet-queue` path; other paths are redacted),
  counts by kind, tasks created or found, and quota current + projected.
  Credentials and URL query/fragment data are never printed.
- `test_drain_events.py` — the design §6 drain-runner oracles
  (high-water stop, failure resume, replay dedupe) plus the
  signal-clearing, key-form, log-only-kind, and thresholds drift
  guards, and the C2-S3 oracles: a drain over each of pr_open,
  ci_failure, mention and pr_review ensures exactly one task per
  item against a fake log, pr_open/pr_review share the PR's one
  task (the review packet names its review), and multi-kind
  reports carry the quota lines, plus the #17131 quota-file
  oracles (record reaches the report, missing leg says so,
  malformed file is a usage error). Run: `python3 -m unittest test_drain_events -v`.
- `detector/event-drain-detect.sh` — the Muse host detector,
  following the enrolment wake pattern: it polls the
  `drain-due:*` watermark keys and wakes Muse naming the due
  kinds. Install: copy to `~/hooks/scripts/`.
- `detector/event-drain.json` — the hook definition for the
  detector. Install: copy to `~/hooks/definitions/`.

## Running the drain

Observe-only is the default (reports what it _would_ ensure,
writes nothing):

```
drain_events.py [--kind KIND ...] [--all-kinds]
drain_events.py --run            # actually drain the due kinds
```

Live mode reads the fleet-queue store over the libSQL
`/v2/pipeline` route using `curl`: `TURSO_QUEUE_URL` plus a token from
`--token-file` / `TURSO_QUEUE_TOKEN_FILE` / `TURSO_QUEUE_TOKEN`. The
bearer header is passed to curl through stdin config, never argv or a
temporary file; this is the same transport used by the installed Muse
detector for the D1 Gateway.
Enqueues go through `fleet queue enqueue` (broker route via
`--broker-url` / `--queue-token-file` when needed). `--fixture
JSON` runs the whole decision path offline against a fixture
(`{"events": [...], "watermarks": {...}, "quota": {...}}`).

The report's quota lines source from a quota record file in live
mode: `--quota-file PATH` (env `EVENT_DRAIN_QUOTA_FILE`) points
at a JSON record `{"current": ..., "projected": ...}` written by
the quota gatherer + C4's prediction records (in fixture mode it
overrides the fixture's embedded `quota` when given). A malformed
or unreadable quota file is a configuration error (exit 2); a
record missing a leg keeps that leg's plain-spoken line.

Exit codes: 0 = drain completed (a kind may report a failure and
keep its signal), 2 = configuration/usage error, 3 = the store
could not be read at all.

## The wake path (D4)

1. Worker sets `drain-due:<kind>` (count leg on append, age leg on
   its 5-minute cron).
2. The detector on the Muse host (`detector/event-drain.json`:
   `poll_interval_secs: 60`, `script_timeout_secs: 600`) polls those
   keys; when any are set it wakes Muse with the `event-drain` hook,
   naming the due kinds.
3. Muse runs `drain_events.py --run` for the named kinds and
   surfaces the report.
4. The runner clears each signal only after advancing its cursor;
   a failed drain leaves the signal set, so the next detector
   pass wakes Muse again.

## CI schedule

`test_drain_events.py` runs daily in CI inside
`.github/workflows/scripts-test.yml` (`17 7 * * *` UTC +
`workflow_dispatch`, #17716); see
`../../../doc/fleet-schedule-registry.md`.

# Slice: #3989 C4/C5 — per-store RPO freshness of the current restore point

**Issue:** [#3989](https://github.com/developing-today/code/issues/3989) — impl(pm-stack): move stateful services off the laptop and prove host failover
**Criteria:** 4 (_"A cold restore from an off-machine verified backup succeeds for each service-owned store…"_) and 5 (_"Measured RTO/RPO are recorded … and meet or explicitly revise the #1258 proposals"_), evidence half. This is the "next slice" named by `doc/pm-stack/slice-c6-health-visibility.md`: _"after this PR, `<one command>` shows `<one measured number>` for off-machine restore source selection / freshness verification."_
**Slice type:** evidence/restore-planning slice, not a data migration, not a drill, not a gate change. It pins one measurable statement to a command: after this PR, `python3 pm-stack/scripts/restore-freshness.py --record <run record>` shows the current restore point and its measured age against every store's #1258 RPO target.

## What landed

- `pm-stack/scripts/restore-freshness.py` — a read-only reporter. It reads exactly one pm-dashboard-backup run record (the `.last-run.json` shape), verifies the generation by composing the promotion gate's own definition (`restore-point-check.py`'s `check_record_data`, so "verified" can never drift between the gate and the reporter: complete generation, archive identity, verified local/R2/Drive copies, valid non-future finish time), then prints the restore point and one line per store — aggregator (15 min), Kaneo (1 h), Grist (24 h), Pad (24 h) — `WITHIN (margin …)` or `EXCEEDS by …`. Exit 0 only when the generation is verified and every store is within target; exit 1 when the generation is unverified (no per-store lines are printed — an unverified generation is not a restore point) or any store is past target; exit 2 on usage error (strict #3352 argument contract: `--record FILE [--now ISO8601]`, no positionals or abbreviations, parse before any read).
- `pm-stack/scripts/restore-freshness.test.py` — 21 tests, wired into [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml) ("Test restore-freshness reporter suite"; nightly `17 7 * * *` UTC + `workflow_dispatch`, tracked in [`doc/fleet-schedule-registry.md`](../fleet-schedule-registry.md) Surface 4) and registered in `.github/test-suite-registry.json` as `pm-stack.restore-freshness`. The oracle is the 2026-11-23 drill record itself (below).
- `doc/pm-stack/COLD-RESTORE-RUNBOOK.md` step 7 now names the command as the source of the restore point's per-store RPO ages for drill records.

## The oracle, and what the command shows on it

The 2026-11-23 laptop-off drill (`doc/pm-stack/restore-drills/2026-11.md`, run 3) restored every store from the dashboard generation finished `2026-11-22T10:41:20Z` and declared loss at `2026-11-23T07:10:27Z`; its verdict table was computed by hand. Replaying that generation at that declare time:

```
RESTORE POINT: generation 2026-11-22 finished 2026-11-22T10:41:20Z; archive sha256 8f4cec6c4991…; local/R2/Drive verified
AGE AT 2026-11-23T07:10:27Z: 20h29m
aggregator RPO: age 20h29m vs target 15m00s — EXCEEDS by 20h14m
kaneo RPO: age 20h29m vs target 1h00m — EXCEEDS by 19h29m
grist RPO: age 20h29m vs target 24h00m — WITHIN (margin 3h30m)
pad RPO: age 20h29m vs target 24h00m — WITHIN (margin 3h30m)
VERDICT: NOT FRESH — 2 of 4 stores past RPO target
```

The four verdicts match the drill's table (aggregator MISS, Kaneo MISS, Grist met, Pad met). The drill's RPO figures (20h47m / 20h40m / 20h29m) are measured to each store's newest restored record; the reporter's number is the generation age — the figure an operator can know _before_ a restore, which is the number restore planning needs. Where they differ, the verdicts agree on the drill's own timestamps, and the test suite pins exactly that agreement plus the boundary rule (within ⟺ age ≤ target, swept deterministically) and the fail-closed cases (failed generation, missing archive identity, an unverified copy leg, missing/naive/future finish time).

## Acceptance state (checked against `origin/main`, not the issue's checkboxes)

| Criterion                                                                     | State     | Effect of this slice                                                                                                                                                                                                                                         |
| ----------------------------------------------------------------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1. Deployment target + ownership map                                          | Partial   | Unchanged (see the C6 doc).                                                                                                                                                                                                                                  |
| 2. Runtime/data usable laptop-off                                             | Unchecked | Unchanged — owned by #15008 (blocked; live cutover).                                                                                                                                                                                                         |
| 3. Route move keeps Access hostname; old writer fenced                        | Unchecked | Unchanged — fencing checker landed earlier; the promotion itself is #15008.                                                                                                                                                                                  |
| 4. Cold restore from off-machine verified backup per store + laptop-off drill | Partial   | The restore point an operator would select is now identified and freshness-verified by one command instead of by hand from the run record; the drill itself remains as recorded 2026-11-23, with true new-host provisioning still unmeasured.                |
| 5. Measured RTO/RPO recorded, met or explicitly revised                       | Partial   | The per-store RPO half of the measurement is now reproducible on demand for the current restore point (the drill's misses — aggregator and Kaneo against the daily cadence — reproduce exactly); RTO and the cadence question (#1514 / #1258) are unchanged. |
| 6. Backup visibility in health/watchdog                                       | Checked   | Unchanged (C6).                                                                                                                                                                                                                                              |
| 7. Dev/test path; rollback without two writers                                | Unchecked | Not evaluated by this slice.                                                                                                                                                                                                                                 |

## Explicitly not claimed

No restore was executed, no drill was run, no cutover, no writer fencing, no change to any backup job or to the promotion gates (the gates keep their flat bound and their one-generation discipline; this reporter is not a gate and authorizes nothing). No live RPO result is claimed for today's backups: the command's verdict on a live record is evidence for whoever runs it, recorded here only for the drill's archived generation. The Kaneo 1 h and aggregator 15 min targets remain unmet against the daily cadence — this slice makes that visible on demand; closing it is #6816 criterion 1 / #6815, not this slice.

## Next slice

Criteria 2/3 stay with #15008. The remaining code-shaped gap on this issue is criterion 7's rollback half: the runbook asserts rollback "without losing writes or creating two active writers", but no checker pins the rollback path the way `fence-check.sh` pins promotion — a rollback-fence/read-only verification slice is the smallest next move that does not need the cutover to land first.

_Orchestrator note: this doc is the slice's evidence artifact only. It does not tick the issue checkboxes in GitHub — that happens with the PR link on #3989 (see PR description)._

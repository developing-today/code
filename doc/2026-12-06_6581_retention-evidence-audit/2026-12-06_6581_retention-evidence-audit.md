# #6581 retention evidence audit

Date: 2026-12-06 UTC. Lane: `agent-next-23-local`. Scope: inspect checked-in
backup/retention sources and dated GitHub workflow metadata for the open
retention criterion. No production database was queried, and no production
backup or restore was run.

## Findings

| Area                    | Sourceable evidence                                                                                                                                                                                                                                                                                                       | What it establishes                                                                                                          | Still unverified                                                                                                                                                                                                       |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Agent mirror exports    | [`pkgs/agent-backup/README.md`](../../pkgs/agent-backup/README.md) describes `runtime-db-export`, a six-hour job that copies runtime records into Turso `muse-mirror`.                                                                                                                                                    | A checked-in export design and destination for the runtime mirror.                                                           | It does not establish a current successful run, a cold backup of the mirror, `agent.events`/`agent.quota_records` coverage, retention, checksum, or an isolated restore. Runtime export completion is not established. |
| CI ledger hot retention | [`prune-ci-events.py`](../../pkgs/github-ci/worker/scripts/prune-ci-events.py) implements the 90-day hot-row prune.                                                                                                                                                                                                       | The hot-retention mechanism exists in source.                                                                                | The source does not establish current scheduled execution, cold-export coverage beyond 90 days, the last successful export, or an isolated restore.                                                                    |
| Cold-store verification | [`cold-store-reaper.yml`](../../.github/workflows/cold-store-reaper.yml) runs package tests and the worker local proof. The latest observed run was [47541792211](https://github.com/developing-today/code/actions/runs/47541792211), completed successfully on 2026-12-05 at `db67962b235b20333f75ca00f9c6a2cd984e6755`. | That workflow's software checks passed for that revision. This is test evidence, not a production export or restore receipt. | No dated run artifact tied to either #6581 data set was present in the inspected workflow result. The workflow does not prove backup cadence, table/window coverage, retention, or restore.                            |
| Restore verifier        | [`turso-mesh-restore-verify.py`](../../pkgs/cold-store-reaper/scripts/turso-mesh-restore-verify.py) provides a source-level restore verification path.                                                                                                                                                                    | Restore verification code is available.                                                                                      | An implementation and its tests do not establish that a production restore ran. An isolated restore result is not established.                                                                                         |

The existing mirror export path and CI hot prune are useful source evidence,
but neither supplies the dated operational proof required by #6581. The
successful GitHub run above exercised tests; it is not evidence that the job
exported production data. No checksum, source/table inventory, date window,
retention result, or restore report for these obligations was returned by
that run.

## Next evidence needed

For each obligation, attach an already-existing dated run receipt or manifest
that names the source and destination, covered tables and time window,
successful export time, checksum, retention policy in effect, and isolated
restore result. If an item has no such artifact, record it as a gap; do not
infer it from the source code, a test workflow, or the November recovery
archive. No new production export, schedule change, pruning, or restore is
part of this slice.

This receipt moves no operational acceptance criterion to complete. The
#6581 retention criterion remains open pending the evidence above.

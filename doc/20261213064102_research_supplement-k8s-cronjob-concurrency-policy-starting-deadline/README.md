# Research Supplement: Kubernetes `CronJob` -- `concurrencyPolicy`, `startingDeadlineSeconds` & Missed-Schedule Limits

- **Batch**: `21513-b98` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F127`-`F129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes `CronJob` scheduling, deadline, and missed-run semantics from [Kubernetes CronJob Concepts (Current)](https://kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/) and [Kubernetes v1.34 CronJob Documentation](https://v1-34.docs.kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/). It clarifies how `startingDeadlineSeconds` interacts with the 10-second controller polling loop, how `concurrencyPolicy: Forbid` counts skipped schedules as missed, and how Kubernetes evolved its `> 100` missed-schedules handling.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `startingDeadlineSeconds` & the 10-Second Controller Loop

- **Polling Interval Caution**: The `CronJob` controller evaluates schedules every **10 seconds**. Setting `startingDeadlineSeconds` to a value **less than 10 seconds** can cause a `CronJob` to never be scheduled.
- **Missed-Count Window Shift**:
  - When `startingDeadlineSeconds` is **unset (`nil`)**, the controller counts missed schedules from the **last scheduled time** until now.
  - When `startingDeadlineSeconds` is **set** (e.g., `200`), the controller counts missed schedules only within the trailing **`startingDeadlineSeconds` window** (the last 200 seconds) until now, rather than since the last run.

### 2.2 `concurrencyPolicy: Forbid` & Missed Schedule Accounting

- A schedule is counted as **missed** whenever the controller fails to create a `Job` at its scheduled time -- **including** when `concurrencyPolicy: Forbid` skips a trigger because the previous `Job` is still running.
- Consequently, a long-running `Job` under `concurrencyPolicy: Forbid` on a 1-minute schedule accumulates 1 missed schedule per minute while it runs.

### 2.3 The 100-Missed-Schedules Threshold (Version Evolution)

- **Historical Behavior (e.g., Kubernetes v1.34)**: If the controller counted **more than 100** missed schedules in the lookback window, it **refused to start the Job** and logged an error (`Cannot determine if job needs to be started. Too many missed start time (> 100). Set or decrease .spec.startingDeadlineSeconds or check clock skew.`), stranding CronJobs after prolonged outages or long `Forbid` overlaps unless `startingDeadlineSeconds` was set.
- **Current Behavior**: If more than 100 schedules are missed, the controller records a `TooManyMissedTimes` Warning Event (`too many missed start times. Set or decrease .spec.startingDeadlineSeconds or check clock skew`) and **still starts one Job for the most recent missed schedule** (earlier missed schedules are never retroactively executed).

## 3. Architecture & Operational Guardrails

| Hazard                                                                          | Root Cause                                                                                   | Guardrail                                                                                                |
| ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| CronJob silently never fires                                                    | `startingDeadlineSeconds` configured below `10` (shorter than the 10-second controller tick) | Always set `startingDeadlineSeconds >= 15` (commonly `60`-`300`) when specifying a start deadline        |
| CronJob permanently stalled on older clusters after outage or long `Forbid` run | Unset `startingDeadlineSeconds` causes `> 100` missed schedules since last run               | Set a bounded `startingDeadlineSeconds` (e.g., `200`) so the missed-count window cannot exceed 100 ticks |
| Duplicate overlapping batch runs corrupting shared state                        | Default `concurrencyPolicy: Allow` starts new Jobs while slow prior Jobs remain active       | Explicitly set `concurrencyPolicy: Forbid` (or `Replace`) and design Job handlers to be idempotent       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [CronJob -- Kubernetes Documentation (Current)](https://kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/)
- [CronJob -- Kubernetes v1.34 Documentation](https://v1-34.docs.kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | CronJob silently never fires | `startingDeadlineSeconds` configured below `10` (shorter than the 10-second controller tick) | Always set `startingDeadlineSeconds >= 15` (commonly `60`-`300`) when specifying a start deadline |
  | CronJob permanently stalled on older clusters after outage or long `Forbid` run | Unset `startingDeadlineSeconds` causes `> 100` missed schedules since last run | Set a bounded `startingDeadlineSeconds` (e.g., `200`) so the missed-count window cannot exceed 100 ticks |
  | Duplicate overlapping batch runs corrupting shared state | Default `concurrencyPolicy: Allow` starts new Jobs while slow prior Jobs remain active | Explicitly set `concurrencyPolicy: Forbid` (or `Replace`) and design Job handlers to be idempotent |

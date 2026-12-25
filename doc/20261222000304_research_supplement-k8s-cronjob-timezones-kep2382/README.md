# Research Supplement: Kubernetes KEP-2382 -- Time Zones in CronJobs

- **Primary source**: Kubernetes Enhancement Proposal KEP-2382, "Time Zones in CronJobs" (`sig-apps`), Alpha in 1.24, Beta in 1.25, GA in Kubernetes 1.27.
- **Canonical URL**: `https://github.com/kubernetes/enhancements/tree/master/keps/sig-apps/2382-cronjob-timezones`
- **Track / Batch**: Track F (`F682-F684`) / `21513-b514`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation: First-Class Local Timezone Scheduling

Before KEP-2382, Kubernetes `CronJob` schedules were interpreted exclusively in the local timezone of the `kube-controller-manager` process (almost always UTC). Workloads tied to business hours or regional Daylight Saving Time (DST) boundaries had to either adjust schedules twice a year manually or rely on an undocumented `CRON_TZ=` prefix inside `spec.schedule` that bypassed API validation and risked silent controller failure on invalid zone names.

## 2. API Surface and Validation Rules

KEP-2382 adds an optional string field `spec.timeZone` to `batch/v1` `CronJob`:

```yaml
apiVersion: batch/v1
kind: CronJob
metadata:
  name: nightly-billing
spec:
  schedule: "0 2 * * *"
  timeZone: "America/Chicago"
```

- **Default when omitted or empty**: Falls back to the `kube-controller-manager` local timezone (preserving full backwards compatibility).
- **Admission validation**: The API server validates `spec.timeZone` against the embedded Go `time/tzdata` IANA Time Zone Database (rejecting `"Local"`, unknown identifiers, or malformed paths at admission time rather than failing asynchronously in the controller).
- **Mutual exclusion with `CRON_TZ` / `TZ`**: Setting `spec.timeZone` alongside an inline `CRON_TZ=` or `TZ=` prefix in `spec.schedule` is rejected by validation; inline `CRON_TZ=` is officially discouraged in favor of `spec.timeZone`.

## 3. Daylight Saving Time (DST) Edge Cases

Because `spec.timeZone` uses full IANA zone rules, schedules landing inside DST transitions behave according to standard local-clock semantics:

- **Spring-forward gap (non-existent local time)**: A job scheduled for `02:30` in `America/Chicago` on the spring-forward date will **not run** on that day because `02:30` does not exist.
- **Fall-back overlap (repeated local time)**: A job scheduled during the repeated hour (`01:30`) can trigger only once or behave differently depending on the cron library's evaluation window; Kubernetes documentation recommends avoiding schedules between `01:00` and `03:00` local time for DST-observing zones if exact once-per-day firing is critical.

## 4. Operational Notes

- **Tzdata freshness**: `kube-apiserver` and `kube-controller-manager` embed Go's `time/tzdata` fallback when host `/usr/share/zoneinfo` is absent; keeping cluster patch versions current ensures regional DST rule changes (e.g., countries abolishing DST) stay accurate.

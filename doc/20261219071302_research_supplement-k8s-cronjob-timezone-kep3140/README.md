# Research Supplement: Kubernetes KEP-3140 -- TimeZone Support in CronJob

- Track: Track F (`F508-F510`)
- Batch: `21513-b384`
- Primary Source: Kubernetes Enhancements KEP-3140 (`sig-apps`), _TimeZone support in CronJob_ (Alpha v1.24, Beta v1.25, Stable/GA v1.27; feature gate `CronJobTimeZone`).
- Reference URL: https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3140-TimeZone-support-in-CronJob/README.md
- Tracking Issue: https://github.com/kubernetes/enhancements/issues/3140

## 1. Motivation and API Surface

Prior to KEP-3140, every `batch/v1` `CronJob` schedule was evaluated in the local time zone of the `kube-controller-manager` process, forcing users to guess or manually translate schedules when clusters ran in UTC or another region. Informal prefixes such as `TZ=` or `CRON_TZ=` inside `.spec.schedule` were unsupported implementation details of the underlying cron parser and were later forbidden on creation (while preserving update compatibility for existing objects) during GA graduation.

KEP-3140 adds an optional pointer field to `CronJobSpec`:

- `.spec.timeZone` (`*string`): When omitted or empty (`nil`), the controller preserves backwards-compatible behavior by using the `kube-controller-manager` local time zone. When set, the controller evaluates `.spec.schedule` and computes the next run time in the specified IANA time zone.

## 2. Validation, Packaging, and Rollback Semantics

- **Timezone Database Validation**: `kube-apiserver` validates `.spec.timeZone` against the embedded Go timezone database (adding roughly 500 kB to `kube-apiserver` and `kube-controller-manager` binaries, falling back to Go's internal tzdata package if system tzdata is absent).
- **Control-Plane Coupling**: Both `kube-apiserver` and `kube-controller-manager` participate in the feature (`CronJobTimeZone` gate during Alpha/Beta; default `true` and locked at GA in v1.27).
- **Rollback Behavior**: If the feature gate was disabled pre-GA, CronJobs without `.spec.timeZone` behaved identically, while CronJobs with `.spec.timeZone` fell back to scheduling as if the field were unset.

## 3. Operational Metrics and Risk Considerations

- **Observability**: `kube-controller-manager` exposes `cronjob_controller_rate_limiter_use` and `cron_job_creation_skew` to track scheduling skew and rate-limiter pressure.
- **Thundering-Herd Risk**: Users can author multiple CronJobs with distinct `.spec.timeZone` values that resolve to the same UTC instant, requiring cluster operators to keep controller-manager capacity and rate limits tuned accordingly.
- Primary Source: Kubernetes Enhancements KEP-3140 (`sig-apps`), *TimeZone support in CronJob* (Alpha v1.24, Beta v1.25, Stable/GA v1.27; feature gate `CronJobTimeZone`).

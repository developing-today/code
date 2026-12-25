# Track G Supplement (G73-G75): Prometheus Alertmanager -- Routing Trees, Grouping Timers & Inhibition Rules

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Tracing, Logging & Reliability) -- `G73`, `G74`, `G75`
- **Created**: 2026-12-12T10:33:00Z

## 1. Scope & Motivation

When a network partition, database failover, or node crash hits a cluster,
Prometheus can fire dozens of correlated alerts across instances and rule
groups simultaneously. Alertmanager sits between Prometheus and paging/chat
receivers to deduplicate, group, route, inhibit, and silence alerts so on-call
engineers receive one actionable incident notification instead of an alert
storm.

## 2. Core Timers, Routing & Inhibition (`G73`)

| Setting / Mechanism   | Default / Semantics                                                                            | Tuning Trade-Off                                                                                                                                     |
| --------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`group_by`**        | Label list defining alert bundles (e.g., `[alertname, cluster, service]`)                      | Coarser grouping shrinks notification volume; finer grouping preserves per-component routing                                                         |
| **`group_wait`**      | Default `30s`; initial buffer before sending the first notification for a new group            | Too short: misses sibling alerts or inhibiting alerts; too long: delays paging. Alerts resolving before `group_wait` elapses send zero notifications |
| **`group_interval`**  | Recurring timer after `group_wait` (commonly `5m`)                                             | Sends an update when new alerts fire or existing alerts resolve in the group; also bounds notification context timeout                               |
| **`repeat_interval`** | Resend cadence when nothing changed in the group (commonly `4h`)                               | Reminds responders of unacknowledged ongoing alerts without spamming every evaluation cycle                                                          |
| **`inhibit_rules`**   | Suppresses lower-severity target alerts when a matching higher-severity source alert is firing | Example: suppress `severity="warning"` latency/error alerts when `severity="critical"` `InstanceDown` fires for the same `cluster`/`service`         |

Primary references:

- Prometheus Official Documentation -- Alertmanager Configuration (`route`, `group_wait`, `group_interval`, `repeat_interval`, `inhibit_rules`): https://prometheus.io/docs/alerting/latest/configuration/

## 3. Configuration Pitfalls (`G74`)

- **`group_wait` Shorter Than Inhibiting Alert Arrival**: If a symptom alert
  fires 15 seconds before the root-cause alert and `group_wait` is `5s`, the
  symptom alert pages before the inhibition rule can take effect.
- **Unintended `continue: false` Short-Circuiting**: Routes are evaluated
  top-to-bottom and stop at the first matching child route unless
  `continue: true` is set; placing a broad catch-all matcher above a specific
  team route silently diverts pages.
- **Over-Broad Inhibition Matchers**: Omitting `equal` labels (such as
  `cluster`, `namespace`, or `service`) in an `inhibit_rules` entry causes a
  single critical alert in staging to suppress unrelated warnings in
  production.

## 4. Alerting Hygiene Guidelines for ID (`G75`)

1. **Require Explicit `equal` Scope Labels on Every `inhibit_rules` Entry**:
   Always scope inhibition by at least `cluster` and `service` (or `instance`)
   so an incident in one environment never silences another.
2. **Keep `group_wait` >= One Prometheus Evaluation Interval (e.g., `30s`)**:
   Give correlated rule groups and inhibiting alerts time to arrive before
   dispatching the first page.
3. **Validate Alertmanager Routing Trees in CI**: Run `amtool check-config` and
   `amtool config routes test` on every config change to verify matcher
   precedence before deploying.
   | Setting / Mechanism | Default / Semantics | Tuning Trade-Off |
   | --- | --- | --- |
   | **`group_by`** | Label list defining alert bundles (e.g., `[alertname, cluster, service]`) | Coarser grouping shrinks notification volume; finer grouping preserves per-component routing |
   | **`group_wait`** | Default `30s`; initial buffer before sending the first notification for a new group | Too short: misses sibling alerts or inhibiting alerts; too long: delays paging. Alerts resolving before `group_wait` elapses send zero notifications |
   | **`group_interval`** | Recurring timer after `group_wait` (commonly `5m`) | Sends an update when new alerts fire or existing alerts resolve in the group; also bounds notification context timeout |
   | **`repeat_interval`** | Resend cadence when nothing changed in the group (commonly `4h`) | Reminds responders of unacknowledged ongoing alerts without spamming every evaluation cycle |
   | **`inhibit_rules`** | Suppresses lower-severity target alerts when a matching higher-severity source alert is firing | Example: suppress `severity="warning"` latency/error alerts when `severity="critical"` `InstanceDown` fires for the same `cluster`/`service` |

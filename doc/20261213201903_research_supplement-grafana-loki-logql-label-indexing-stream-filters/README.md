# Research Supplement: Grafana Loki & `LogQL` -- Stream Selectors, Line Filters & Label Cardinality

- **Batch**: `21513-b125` (`code-producer-seat`)
- **Track / Cells**: Track G (`G163`-`G165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `LogQL` query structure, line-filter execution order, and stream-cardinality inspection from [Grafana Loki Documentation: Log queries](https://grafana.com/docs/loki/latest/query/log_queries/) and [LogCLI getting started](https://grafana.com/docs/loki/latest/query/logcli/getting-started/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Stream Selectors & Chained Log Pipelines

- **Mandatory Stream Selector**: Every `LogQL` query begins with a **log stream selector** (e.g., `{app="api", env="prod"}`) that narrows the query to specific indexed label sets.
- **Log Pipeline Stages**: Optionally following the stream selector, a log pipeline chains stage expressions that filter, parse (`json`, `logfmt`, `pattern`, `regexp`), or transform log lines and extracted labels.
- **Label Cardinality Discipline**: Because Loki indexes only stream labels (not full-text log bodies), every unique combination of label values creates a separate log stream. Operators use `logcli` to inspect the number of active log streams and diagnose label cardinality explosions.

### 2.2 Distributed-Grep Line Filters (`|=`, `!=`, `|~`, `!~`)

- **Fast Pre-Parse Filtering**: Line filter expressions perform a **distributed grep** across aggregated logs from the matched streams, discarding non-matching lines using case-sensitive string or regex operators:
  - `|=` -- log line contains string
  - `!=` -- log line does not contain string
  - `|~` -- log line matches regular expression
  - `!~` -- log line does not match regular expression
- **Pushdown Ordering**: Placing cheap literal line filters (`|=`, `!=`) **before** structured parsers (`| json`, `| logfmt`, `| regexp`) and label matchers avoids parsing millions of irrelevant lines, dramatically reducing query CPU and latency.

## 3. Architecture & Operational Guardrails

| Hazard                                                | Root Cause                                                                                    | Guardrail                                                                                                          |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Index explosion and tiny fragmented chunks            | Promoting high-cardinality fields (`user_id`, `trace_id`, `request_id`) to Loki stream labels | Keep stream labels bounded (`env`, `service`, `namespace`) and extract high-cardinality fields at query time via ` | json`/`                                                | logfmt` or structured metadata          |
| Slow `LogQL` queries timing out under high log volume | Running `                                                                                     | json`or`                                                                                                           | regexp` across an entire stream before filtering lines | Place literal substring line filters (` | =`, `!=`) ahead of parsers and label filters in the pipeline |
| Unnoticed stream proliferation                        | No periodic audit of active streams per tenant/service                                        | Audit stream counts and common/excluded labels using `logcli` and enforce per-tenant `max_streams_per_user` limits |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Log queries -- Grafana Loki Documentation](https://grafana.com/docs/loki/latest/query/log_queries/)
- [LogCLI getting started -- Grafana Loki Documentation](https://grafana.com/docs/loki/latest/query/logcli/getting-started/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Index explosion and tiny fragmented chunks | Promoting high-cardinality fields (`user_id`, `trace_id`, `request_id`) to Loki stream labels | Keep stream labels bounded (`env`, `service`, `namespace`) and extract high-cardinality fields at query time via `| json` / `| logfmt` or structured metadata |
  | Slow `LogQL` queries timing out under high log volume | Running `| json` or `| regexp` across an entire stream before filtering lines | Place literal substring line filters (`|=`, `!=`) ahead of parsers and label filters in the pipeline |
  | Unnoticed stream proliferation | No periodic audit of active streams per tenant/service | Audit stream counts and common/excluded labels using `logcli` and enforce per-tenant `max_streams_per_user` limits |

# Research Supplement: PromQL Subqueries, `@` Modifier & `offset` Evaluation Semantics

- **Batch**: `21513-b96` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G124`-`G126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PromQL temporal evaluation modifiers and subquery mechanics from [Prometheus Querying Basics](https://prometheus.io/docs/prometheus/latest/querying/basics/) and [Introducing the `@` Modifier (Prometheus Blog)](https://prometheus.io/blog/2021/02/18/introducing-the-@-modifier/). It details valid selector placement, `@` and `offset` interaction, `start()`/`end()` anchoring for stable range-query rankings, and subquery resolution costs.

## 2. Primary Specification & Grounded Mechanics

### 2.1 The `@` Modifier & Selector Placement Rules

Introduced in Prometheus v2.25.0, the `@` modifier pins the evaluation time of an instant vector selector, range vector selector, or subquery to a fixed Unix timestamp (float literal), independent of the outer query's evaluation timestamp:

- **Valid Syntax**: The `@` modifier **must immediately follow the selector** (or subquery), not an outer aggregation function:
  - Valid: `sum(http_requests_total{method="GET"} @ 1609746000)` and `rate(http_requests_total[5m] @ 1609746000)`
  - Invalid: `sum(http_requests_total{method="GET"}) @ 1609746000`
- **`start()` and `end()` Special Values**: Inside a range query, `@ start()` and `@ end()` resolve to the range query's start and end timestamps respectively and stay constant across every evaluation step. Inside an instant query, both resolve to the instant evaluation time.
- **Fixing `topk()` in Range Queries**: A bare `topk(5, rate(http_requests_total[1m]))` evaluated as a range query re-ranks at every step and can return far more than 5 series across the graph window. Anchoring the ranking selector with `@ end()` (e.g., filtering against `topk(5, rate(http_requests_total[1h] @ end()))`) pins the top-k series set consistently across all steps.

### 2.2 Combining `@` and `offset` (Commutativity & Lookahead)

- When both `@` and `offset` appear on the same selector, `offset` is always applied **relative to the `@` timestamp**, regardless of order:
  - `http_requests_total @ 1609746000 offset 5m` and `http_requests_total offset 5m @ 1609746000` produce identical results.
- Both `@` and negative `offset` values allow a query to **look ahead** of its evaluation time (which must be avoided in recording/alerting rules where future samples do not exist).

### 2.3 Subquery Syntax & Resolution Semantics

A subquery evaluates an instant query across a specified `<range>` at a step `<resolution>` and returns a **range vector** suitable for outer range-vector functions (such as `max_over_time` or `quantile_over_time`):

- **Syntax**: `<instant_query>[<range>:[<resolution>]] [ @ <float_literal> ] [ offset <duration> ]`
- Omitting `<resolution>` (e.g., `rate(http_requests_total[5m])[30m:]`) defaults to the global evaluation interval. Nested subqueries multiply inner evaluations across every outer step and should be replaced by recording rules for frequently queried dashboards or alerts.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                        | Guardrail                                                                                          |
| -------------------------------------------------------- | --------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `topk()` dashboard plots dozens of series instead of `k` | `topk()` re-evaluates membership independently at each range-query step           | Anchor the ranking filter with `@ end()` or `@ start()` so the series set stays fixed across steps |
| PromQL parse errors with `@` or `offset`                 | Placing `@ <ts>` or `offset <dur>` after an aggregation like `sum(...)`           | Attach `@` and `offset` directly to the vector selector, range selector, or subquery               |
| Query engine CPU/memory spikes on ad-hoc subqueries      | Fine `<resolution>` over a long `<range>` inside a range query or nested subquery | Materialize the inner instant expression as a recording rule and query the recorded series         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Querying Basics -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/querying/basics/)
- [Introducing the `@` Modifier -- Prometheus Blog](https://prometheus.io/blog/2021/02/18/introducing-the-@-modifier/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `topk()` dashboard plots dozens of series instead of `k` | `topk()` re-evaluates membership independently at each range-query step | Anchor the ranking filter with `@ end()` or `@ start()` so the series set stays fixed across steps |
  | PromQL parse errors with `@` or `offset` | Placing `@ <ts>` or `offset <dur>` after an aggregation like `sum(...)` | Attach `@` and `offset` directly to the vector selector, range selector, or subquery |
  | Query engine CPU/memory spikes on ad-hoc subqueries | Fine `<resolution>` over a long `<range>` inside a range query or nested subquery | Materialize the inner instant expression as a recording rule and query the recorded series |

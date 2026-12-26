# Research Supplement: OpenTelemetry Span Links & Span Events -- Async Batch & Fan-In Causality

- **Batch**: `21513-b121` (`code-producer-seat`)
- **Track / Cells**: Track G (`G157`-`G159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OpenTelemetry Span Events and Span Links semantics, attribute attachment rules, and parent-child vs. causal-link modeling for asynchronous batch workloads from [OpenTelemetry Concepts: Traces](https://opentelemetry.io/docs/concepts/signals/traces/) and [OpenTelemetry Instrumentation API](https://opentelemetry.io/docs/languages/js/instrumentation/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Span Events vs. Span Attributes

- **Zero-Duration Timestamped Records**: A **Span Event** is a structured, timestamped annotation attached to a span (`name`, `timestamp`, optional `attributes`) representing a discrete point-in-time occurrence with no duration (such as a cache miss, retry attempt, or exception).
- **Exceptions as Events**: `recordException(...)` is syntactic sugar for emitting a standardized Span Event with exception semantic attributes on the active span.
- **When to Prefer Events vs. Attributes**: Use **Span Attributes** for properties that describe the entire span (e.g., `http.route`, `db.system`), and **Span Events** when the exact timestamp within the span's lifetime matters or when the same milestone occurs multiple times during a single span.

### 2.2 Span Links for Async & Fan-In Causality

- **Cross-Trace / Multi-Parent Relationships**: Every OpenTelemetry span has at most **one** `parent_id`, which models synchronous RPC trees cleanly but cannot represent a single batch consumer span that processes 50 messages originating from 50 distinct producer traces.
- **Causal Linking**: A **Span Link** associates a span with zero or more other `SpanContext`s (each with optional link-scoped attributes) in the same or different traces. Links are typically supplied at span creation time (via `SpanBuilder::addLink`) so head-based samplers can inspect linked contexts when making sampling decisions.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                                       | Guardrail                                                                                                            |
| ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Broken or arbitrarily single-parented batch consumer traces | Assigning the first message's `SpanContext` as the batch span's parent and dropping all other messages' contexts | Start the batch consumer as a new root span and attach every consumed message's `SpanContext` as a **Span Link**     |
| High-cardinality span explosion from minor milestones       | Creating child spans for sub-microsecond in-process events or retries                                            | Record point-in-time milestones and retries as **Span Events** on the enclosing span instead of spawning child spans |
| Unbounded span memory growth in long-running workers        | Attaching thousands of Span Events or Span Links to a single long-lived span                                     | Respect SDK `SpanLimits` (`max_events`, `max_links`) and keep spans scoped to bounded units of work                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Traces -- OpenTelemetry Documentation](https://opentelemetry.io/docs/concepts/signals/traces/)
- [Instrumentation (Span Events & Span Links) -- OpenTelemetry Documentation](https://opentelemetry.io/docs/languages/js/instrumentation/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Broken or arbitrarily single-parented batch consumer traces | Assigning the first message's `SpanContext` as the batch span's parent and dropping all other messages' contexts | Start the batch consumer as a new root span and attach every consumed message's `SpanContext` as a **Span Link** |
  | High-cardinality span explosion from minor milestones | Creating child spans for sub-microsecond in-process events or retries | Record point-in-time milestones and retries as **Span Events** on the enclosing span instead of spawning child spans |
  | Unbounded span memory growth in long-running workers | Attaching thousands of Span Events or Span Links to a single long-lived span | Respect SDK `SpanLimits` (`max_events`, `max_links`) and keep spans scoped to bounded units of work |

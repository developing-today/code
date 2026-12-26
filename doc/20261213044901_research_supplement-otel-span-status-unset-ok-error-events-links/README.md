# Research Supplement: OpenTelemetry Span Status (`Unset`/`Ok`/`Error`), Span Events & Span Links

- **Batch**: `21513-b94` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G121`-`G123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OpenTelemetry trace modeling rules from [Traces -- OpenTelemetry](https://opentelemetry.io/docs/concepts/signals/traces/), [Instrumentation -- OpenTelemetry](https://opentelemetry.io/docs/languages/python/instrumentation/), and [How OpenTelemetry Records Errors -- OpenTelemetry Blog](https://opentelemetry.io/blog/2024/otel-errors/). It clarifies the counterintuitive semantics of `Unset` vs `Ok` vs `Error`, explains why exception span events are decoupled from span status, and distinguishes causal `Span Links` from parent-child nesting.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `Span Status`: `Unset` vs `Ok` vs `Error`

Every span carries a status code that can be updated at any time before the span ends:

- **`Unset` (default)**: Indicates the operation completed without a recorded error. Instrumentation libraries should leave successful spans as **`Unset`** rather than forcing `Ok`.
- **`Error`**: Indicates the tracked operation failed (for example, an HTTP `500` on a server span).
- **`Ok`**: Reserved for application developers who want to **explicitly** assert that a span is error-free (for example, overriding a library-level error condition that the application intentionally handled and recovered from). Setting `Ok` on every normal span is unnecessary and discouraged in shared instrumentation libraries.

### 2.2 `Span Events` & `RecordException` Decoupling

- **Embedded Structured Messages**: A span event is a timestamped, structured log-like record attached to a span (with its own attributes) representing something that happened during the span's lifetime.
- **Exceptions Do Not Automatically Force `Error`**: Recording an exception via `RecordException` (capturing `exception.type`, `exception.message`, and stack trace) is **decoupled** from setting span status to `Error`. This allows recording a caught/retried exception event on a span whose final status remains `Unset` or `Ok`. When an unhandled failure occurs, instrumentation must **both** record the exception event and set status to `Error`.

### 2.3 `Span Links` vs Parent-Child Relationships

A span can be created with zero or more `Span Links`, each pointing to another `SpanContext`. Unlike a parent-child edge (which implies synchronous nested execution within one trace tree), a `Span Link` expresses a **causal association** without making the new span a child -- essential for:

- Batch consumers processing messages produced by multiple upstream traces.
- Asynchronous queue workers, fan-in/fan-out workflows, or scheduled follow-up jobs.

## 3. Instrumentation Guardrails

| Hazard                                                         | Root Cause                                                                               | Guardrail                                                                                                                       |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Application cannot suppress expected errors in instrumentation | Library unconditionally stamps `Status = Ok` or conflates `RecordException` with `Error` | Leave normal spans `Unset` in libraries; set `Error` only on true operation failure and reserve `Ok` for explicit app overrides |
| Missing error flags in trace UI despite stack traces           | Calling `RecordException` without also setting `Status = Error` on fatal failures        | Always pair `RecordException` with `set_status(Error)` when the span itself fails                                               |
| Broken giant traces on batch workers                           | Attaching a batch consumer as a child of one arbitrary producer trace                    | Start a new root span for the batch worker and attach every producer `SpanContext` via `Span Links`                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Traces -- OpenTelemetry Documentation](https://opentelemetry.io/docs/concepts/signals/traces/)
- [Instrumentation -- OpenTelemetry Documentation](https://opentelemetry.io/docs/languages/python/instrumentation/)
- [Dude, where's my error? How OpenTelemetry records errors -- OpenTelemetry Blog](https://opentelemetry.io/blog/2024/otel-errors/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Missing error flags in trace UI despite stack traces | Calling `RecordException` without also setting `Status = Error` on fatal failures | Always pair `RecordException` with `set_status(Error)` when the span itself fails |
  | Broken giant traces on batch workers | Attaching a batch consumer as a child of one arbitrary producer trace | Start a new root span for the batch worker and attach every producer `SpanContext` via `Span Links` |

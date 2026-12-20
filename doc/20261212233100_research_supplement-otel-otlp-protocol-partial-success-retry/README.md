# Track G Supplement (G106-G108): OpenTelemetry Protocol (OTLP) -- Partial Success, Retryable Statuses & Throttling

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Metrics & Logging) -- `G106`, `G107`, `G108`
- **Created**: 2026-12-12T23:31:00Z

## 1. Scope & Motivation

The OpenTelemetry Protocol (OTLP) defines a vendor-neutral request-response
delivery protocol over OTLP/gRPC and OTLP/HTTP (protobuf or JSON) for traces,
metrics, and logs. Production pipelines routinely lose telemetry or trigger
retry storms when exporters conflate partial-success responses, permanent
validation failures, oversized-batch rejections, and transient throttling.

## 2. Full Success vs Partial Success Semantics (`G106`)

OTLP separates delivery outcomes into three distinct classes:

| Outcome             | Wire Signal                                                                                      | Client Action                                                                                                                               |
| ------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **Full Success**    | OTLP/gRPC `OK` (`0`) or OTLP/HTTP `200 OK` with empty `partial_success`                          | Mark batch acknowledged; note this confirms hop acceptance, not durable downstream storage                                                  |
| **Partial Success** | `OK` / `200 OK` with populated `partial_success` (`rejected_*` count > 0 and/or `error_message`) | **MUST NOT retry the request** (retrying duplicates accepted records); log/surface the rejection count and message for operator remediation |
| **Failure**         | Non-`OK` gRPC status or non-`2xx` HTTP status                                                    | Consult transport-specific retryable status table below                                                                                     |

## 3. Retryable Statuses & `RESOURCE_EXHAUSTED` Disambiguation (`G107`)

- **OTLP/HTTP Retryable Codes**: HTTP `429 Too Many Requests`, `502 Bad Gateway`,
  `503 Service Unavailable`, and `504 Gateway Timeout` are retryable. Permanently
  malformed payloads (`400 Bad Request`) or oversized payloads (`413`) MUST NOT
  be retried.
- **OTLP/gRPC Retryable Codes**: `CANCELLED`, `DEADLINE_EXCEEDED`, `ABORTED`,
  `OUT_OF_RANGE`, `UNAVAILABLE`, and `DATA_LOSS` are retryable; `INVALID_ARGUMENT`,
  `NOT_FOUND`, `ALREADY_EXISTS`, `PERMISSION_DENIED`, `UNAUTHENTICATED`,
  `FAILED_PRECONDITION`, `UNIMPLEMENTED`, `INTERNAL`, and `UNKNOWN` are
  non-retryable.
- **Conditional `RESOURCE_EXHAUSTED` Rule**: Both gRPC message-size guards and
  downstream rate limiters emit `RESOURCE_EXHAUSTED` (code `8`). Per the OTLP
  specification, a client SHOULD treat `RESOURCE_EXHAUSTED` as retryable **only
  if** the server attaches a `google.rpc.RetryInfo` detail in status metadata
  indicating recovery is possible. Without `RetryInfo`, `RESOURCE_EXHAUSTED`
  SHOULD be treated as non-retryable and dropped.

## 4. Throttling, Backpressure & Response Limits (`G108`)

- **Explicit Delay Hints**: On HTTP `429`/`503`, servers MAY return a
  `Retry-After` header (HTTP-date or delay seconds); on gRPC throttling, servers
  attach `google.rpc.RetryInfo` (`retry_delay`). Clients SHOULD honor these
  explicit intervals rather than overriding them with shorter backoff timers,
  falling back to exponential backoff with jitter when no hint is supplied.
- **Response Size Protection**: Clients MUST enforce a response message size
  limit (including after decompression; gRPC defaults of `4 MiB` are typical and
  SHOULD be configurable) to prevent memory exhaustion from misconfigured or
  malicious receivers.
- **At-Least-Once Boundary**: If a receiver commits a batch and the response is
  lost in flight, client retry produces duplicates; downstream pipelines must
  treat OTLP as at-least-once hop-to-hop delivery.

## 5. Primary References

- OpenTelemetry Protocol (OTLP) Specification (1.12.0):
  https://opentelemetry.io/docs/specs/otlp/
- OpenTelemetry Exporter Specification (Retry & Compression):
  https://opentelemetry.io/docs/specs/otel/protocol/exporter/
- OpenTelemetry Collector Issue #15126 (Downstream `RESOURCE_EXHAUSTED` without `RetryInfo`):
  https://github.com/open-telemetry/opentelemetry-collector/issues/15126

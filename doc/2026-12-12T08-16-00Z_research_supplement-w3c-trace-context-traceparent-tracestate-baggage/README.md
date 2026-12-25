# Track G Supplement (G67-G69): W3C Trace Context (traceparent/tracestate) & W3C Baggage Propagation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Tracing, Logging & Reliability) -- `G67`, `G68`, `G69`
- **Created**: 2026-12-12T08:16:00Z

## 1. Scope & Motivation

End-to-end distributed tracing breaks whenever an HTTP gateway, background job
queue, or third-party vendor drops proprietary headers (`X-B3-*`, `X-Amzn-Trace-Id`).
W3C Trace Context (`traceparent` and `tracestate`) standardizes trace identity
propagation across heterogeneous services, while W3C Baggage (`baggage`)
provides an independent channel for propagating application-defined key-value
context -- with strict size limits and trust-boundary privacy rules.

## 2. Header Contracts, Mutation Rules & Limits (`G67`)

| Header            | Purpose & Format                                                                                          | Normative Propagation Rules                                                                                                                                                                                                |
| ----------------- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`traceparent`** | Fixed-length trace position: `version-trace_id-parent_id-trace_flags` (e.g., `00-<32hex>-<16hex>-01`)     | Forwarders MUST preserve unchanged; participants MUST update `parent-id` to the current span ID and reflect recording in the `sampled` flag; invalid `traceparent` requires starting a new trace and dropping `tracestate` |
| **`tracestate`**  | Comma-separated vendor-specific `key=value` list extending `traceparent`                                  | Modified or newly added vendor keys MUST be moved to the leftmost position; participants SHOULD NOT delete other vendors' keys; malformed `tracestate` MUST NOT invalidate `traceparent`                                   |
| **`baggage`**     | Independent application key-value pairs with optional `;property` metadata (percent-encoded in HTTP/gRPC) | Platforms MUST propagate all list-members when total count `<= 64` members AND combined size `<= 8192` bytes; MUST NOT emit partial truncated members                                                                      |

Primary references:

- W3C Recommendation -- Trace Context (`traceparent` & `tracestate`): https://www.w3.org/TR/trace-context/
- W3C Specification -- Propagation Format for Distributed Context (Baggage): https://www.w3.org/TR/baggage/

## 3. Trust-Boundary, Security & Async Propagation Pitfalls (`G68`)

- **Leaking Sensitive Data in `baggage`**: Because `baggage` is automatically
  forwarded to every downstream HTTP/gRPC dependency, placing PII, session
  tokens, or tenant internals in `baggage` leaks them across third-party API
  calls and reverse proxies. Strip or filter `baggage` at outbound trust
  boundaries.
- **Untrusted Inbound `traceparent` Sampling Abuse**: Accepting external client
  `traceparent` headers blindly lets external callers force `sampled=01` on
  every request (trace-backend DoS) or inject colliding trace IDs. At public
  edge gateways, either start a fresh root trace with a Span Link to the client
  context or apply parent-ignoring edge sampling.
- **Never Abuse `tracestate` for Application Metadata**: W3C Trace Context
  explicitly forbids putting non-tracing application properties in `tracestate`;
  use `baggage` for cross-cutting request metadata instead.

## 4. Context Propagation Guidelines for ID (`G69`)

1. **Standardize Internal HTTP, gRPC & Queue Envelopes on W3C `traceparent`,
   `tracestate`, and `baggage`**: Inject and extract context explicitly when
   crossing async queue/message-broker boundaries (recording producer-consumer
   Span Links for batch consumers).
2. **Sanitize Context at Public Ingress & Third-Party Egress**: Start fresh
   root traces (linking inbound `traceparent` when desired) at untrusted public
   edges, and strip internal `baggage` keys before calling external vendors.
3. **Keep `baggage` Small, Non-Sensitive & Bounded**: Stay well below the
   64-member / 8192-byte W3C floor and never copy raw `baggage` keys blindly
   into metric attributes.
   | Header | Purpose & Format | Normative Propagation Rules |
   | --- | --- | --- |
   | **`traceparent`** | Fixed-length trace position: `version-trace_id-parent_id-trace_flags` (e.g., `00-<32hex>-<16hex>-01`) | Forwarders MUST preserve unchanged; participants MUST update `parent-id` to the current span ID and reflect recording in the `sampled` flag; invalid `traceparent` requires starting a new trace and dropping `tracestate` |
   | **`tracestate`** | Comma-separated vendor-specific `key=value` list extending `traceparent` | Modified or newly added vendor keys MUST be moved to the leftmost position; participants SHOULD NOT delete other vendors' keys; malformed `tracestate` MUST NOT invalidate `traceparent` |
   | **`baggage`** | Independent application key-value pairs with optional `;property` metadata (percent-encoded in HTTP/gRPC) | Platforms MUST propagate all list-members when total count `<= 64` members AND combined size `<= 8192` bytes; MUST NOT emit partial truncated members |

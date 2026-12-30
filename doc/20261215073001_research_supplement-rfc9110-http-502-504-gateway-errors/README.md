# RFC 9110: HTTP 502 Bad Gateway and 504 Gateway Timeout

- **Track / Cells**: Track E (`E256`, `E257`, `E258`)
- **Batch**: `21513-b195` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Intermediary-Originated 5xx Failure Semantics

RFC 9110 defines `502 Bad Gateway` (Section 15.6.3) and `504 Gateway Timeout` (Section 15.6.5) specifically for a server acting as a **gateway or proxy** that fails to obtain a valid, timely response from an inbound/upstream server while attempting to fulfill a request:

- **`502 Bad Gateway` (RFC 9110 Section 15.6.3)**: The gateway or proxy received an **invalid response** from an inbound server (for example, a malformed HTTP message, truncated framing, connection reset before response completion, or protocol violation from the upstream process).
- **`504 Gateway Timeout` (RFC 9110 Section 15.6.5)**: The gateway or proxy **did not receive a timely response** from an upstream server that it needed to access to complete the request (upstream read/response deadline expired).

## 2. Boundary with Neighboring 5xx Status Codes

- **`500 Internal Server Error` (Section 15.6.1)**: Originates from an unexpected condition inside the server itself rather than an upstream hop failure.
- **`503 Service Unavailable` (Section 15.6.4)**: Indicates temporary overload or scheduled maintenance on the responding server and may carry a `Retry-After` header.
- **Operational distinction**: Returning `502` vs. `504` lets clients and observability pipelines separate upstream crashes or wire-protocol corruption (`502`) from upstream latency saturation or misconfigured proxy read timeouts (`504`).

## 3. Retry Safety and Idempotency

- Because a `504` timeout -- and many `502` connection resets after request transmission -- leave the upstream execution state **ambiguous**, clients and reverse proxies must only auto-retry **idempotent** methods (e.g., `GET`, `HEAD`, `PUT`, `DELETE` per RFC 9110 Section 9.2.2) unless the application provides an explicit idempotency key.
- Neither `502` nor `504` is heuristically cacheable by default; intermediaries should avoid caching transient gateway failures unless explicit cache-control policy dictates short negative caching.

## 4. Primary Sources

- RFC 9110 -- HTTP Semantics (Sections 15.6.3 and 15.6.5): https://datatracker.ietf.org/doc/rfc9110/

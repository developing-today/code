# Track C Supplement (C67-C69): HTTP RateLimit / RateLimit-Policy Headers & RFC 9110 Retry-After

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Web Protocols, APIs, Caching & HTTP Semantics) -- `C67`, `C68`, `C69`
- **Created**: 2026-12-12T08:59:00Z

## 1. Scope & Motivation

Proprietary `X-RateLimit-*` headers vary wildly across APIs (Unix epoch vs.
delta-seconds, single vs. multi-window quotas, inconsistent casing), forcing
every SDK to hardcode vendor-specific parsers. Meanwhile, `Retry-After`
(RFC 9110 Section 10.2.3) only signals backoff _after_ a client has already hit
`429 Too Many Requests` or `503 Service Unavailable`. The IETF HTTPAPI
`RateLimit` and `RateLimit-Policy` Structured Field headers complement
`Retry-After` by advertising quota policies and remaining service limits on
normal responses so well-behaved clients can pace traffic proactively.

## 2. Standard Header Semantics & Wire Formats (`C67`)

| Header                 | Spec / Format                                                                         | Semantics                                                                                                                                                            |
| ---------------------- | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`RateLimit-Policy`** | `draft-ietf-httpapi-ratelimit-headers` (Structured Field List of Quota Policy Items)  | Advertises the server's named quota policies (e.g., `"default";q=100;w=60`); SHOULD remain stable across responses and supports multiple concurrent windows          |
| **`RateLimit`**        | `draft-ietf-httpapi-ratelimit-headers` (Structured Field List of Service Limit Items) | Reports remaining quota units (`r`) and effective window seconds (`t`) for a named policy (e.g., `RateLimit: "default";r=50;t=30`) on both `2xx` and error responses |
| **`Retry-After`**      | RFC 9110 Section 10.2.3 (non-negative integer delta-seconds OR GMT HTTP-date)         | Signals minimum wait duration on `429`, `503`, `413`, or `3xx` responses; clients MUST handle both integer seconds and HTTP-date formats                             |

Primary references:

- IETF HTTPAPI Working Group -- `draft-ietf-httpapi-ratelimit-headers` (RateLimit header fields for HTTP): https://datatracker.ietf.org/doc/draft-ietf-httpapi-ratelimit-headers/
- IETF RFC 9110 -- HTTP Semantics (`Retry-After` Section 10.2.3 & `503` Section 15.6.4): https://www.rfc-editor.org/info/rfc9110/

## 3. Client & Gateway Operational Pitfalls (`C68`)

- **Advisory, Not a Guarantee**: A `200 OK` carrying `RateLimit: "default";r=1;t=7`
  does not guarantee the next request will succeed -- servers may tighten limits
  dynamically under overload or DDoS, and concurrent callers sharing a partition
  key can exhaust remaining units first.
- **`429` vs. `503` Distinction**: Return `429 Too Many Requests` for per-client
  quota exhaustion and `503 Service Unavailable` for broad service overload or
  maintenance; pair both with `Retry-After` (delta-seconds preferred to avoid
  client clock-skew issues).
- **Synchronized Thundering Herds**: If every throttled client retries at the
  exact `Retry-After` boundary, they create a synchronized spike; clients should
  add small positive jitter (`Retry-After + random_jitter`) rather than retrying
  early.

## 4. API Throttling Contract Guidelines for ID (`C69`)

1. **Always Emit `Retry-After` (Delta-Seconds) on `429` and `503` Responses**:
   Ensure client SDKs parse both integer seconds and HTTP-date formats and add
   positive jitter before retrying.
2. **Adopt Structured-Field `RateLimit` / `RateLimit-Policy` Over Ad-Hoc
   `X-RateLimit-*` Headers**: Support multi-window policies cleanly and never
   treat rate-limit headers as an authorization mechanism.
3. **Allow Gateways Only to Tighten, Never Loosen, Downstream Limits**: If an
   edge proxy enforces a stricter quota than an origin, it may advertise the
   more restrictive policy in `RateLimit`.
   (RFC 9110 Section 10.2.3) only signals backoff _after_ a client has already hit
   | Header | Spec / Format | Semantics |
   | --- | --- | --- |
   | **`RateLimit-Policy`** | `draft-ietf-httpapi-ratelimit-headers` (Structured Field List of Quota Policy Items) | Advertises the server's named quota policies (e.g., `"default";q=100;w=60`); SHOULD remain stable across responses and supports multiple concurrent windows |
   | **`RateLimit`** | `draft-ietf-httpapi-ratelimit-headers` (Structured Field List of Service Limit Items) | Reports remaining quota units (`r`) and effective window seconds (`t`) for a named policy (e.g., `RateLimit: "default";r=50;t=30`) on both `2xx` and error responses |
   | **`Retry-After`** | RFC 9110 Section 10.2.3 (non-negative integer delta-seconds OR GMT HTTP-date) | Signals minimum wait duration on `429`, `503`, `413`, or `3xx` responses; clients MUST handle both integer seconds and HTTP-date formats |

# Track C Supplement (C82-C84): HTTP Prefer & Preference-Applied Headers (RFC 7240)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Protocols) -- `C82`, `C83`, `C84`
- **Created**: 2026-12-12T13:35:00Z

## 1. Scope & Motivation

HTTP clients often wish to suggest optional server processing behaviors -- such
as returning only status metadata instead of echoing a large created resource,
switching to asynchronous `202 Accepted` execution for long-running mutations,
or enforcing strict vs. lenient payload validation -- without causing servers
that do not understand the hint to fail the request (as HTTP `Expect` would).
RFC 7240 standardizes the `Prefer` request header and the optional
`Preference-Applied` response header for negotiable, advisory client hints.

## 2. Standard Preferences & `Preference-Applied` Semantics (`C82`)

| Preference Token                           | Client Intent                                                                                      | Server Response Pattern                                                                     |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| **`respond-async`**                        | Client prefers asynchronous processing over blocking until completion                              | Server MAY return `202 Accepted` with a status/monitor URL (`Location`) instead of blocking |
| **`return=minimal`**                       | Client prefers a minimal response (e.g., `204 No Content`) after a state-changing request          | Avoids serializing and transmitting full resource bodies on `PUT`/`PATCH`/`POST`            |
| **`return=representation`**                | Client prefers the full updated resource representation in the response body                       | Saves a follow-up `GET` round-trip when the client needs server-computed fields             |
| **`wait=<delta-seconds>`**                 | Upper bound (seconds) the client is willing to wait before an async or fallback response           | Often combined with `respond-async` (`Prefer: respond-async, wait=10`)                      |
| **`handling=strict` / `handling=lenient`** | Advises whether the server should reject minor syntactic/semantic issues or process them leniently | Useful for API migrations and schema-validation strictness toggles                          |

Core RFC 7240 rules:

- **Optional Honor**: Servers MAY ignore any `Prefer` token they do not
  recognize or choose not to honor; unlike `Expect`, an unrecognized preference
  MUST NOT trigger a `417` error.
- **`Preference-Applied` Response Header**: Servers MAY include
  `Preference-Applied: return=minimal` when the honored preference is not
  already obvious from the response itself (e.g., distinguishing `handling=strict`
  or `return=representation`).

Primary references:

- RFC 7240 -- Prefer Header for HTTP (J. Snell, June 2014): https://www.rfc-editor.org/info/rfc7240/

## 3. Common API Design Pitfalls (`C83`)

- **Using `Prefer` for Mandatory Safety Invariants**: Because servers and
  intermediaries are explicitly permitted to ignore `Prefer`, never use it for
  security controls, authorization checks, or mandatory idempotency guarantees.
- **Omitting `Vary: Prefer` on Cacheable Responses**: If a cacheable `GET`
  response varies its representation based on `Prefer` (e.g., `return=minimal`
  vs `return=representation`), omitting `Vary: Prefer` causes shared caches to
  serve the wrong variant to other clients.
- **Assuming `Preference-Applied` Is Always Present**: Clients must inspect
  actual status codes (`202` vs `200`/`204`) and payload presence rather than
  relying solely on `Preference-Applied`, which is optional per RFC 7240.

## 4. HTTP API Preference Guidelines for ID (`C84`)

1. **Support `Prefer: return=minimal` / `return=representation` on Write
   Endpoints**: Let high-throughput API clients opt out of response bodies with
   `204 No Content` while preserving ergonomic full-body responses by default.
2. **Pair `Prefer: respond-async, wait=<N>` With `202 Accepted` Job Polling**:
   Allow long-running operations to complete synchronously within `<N>` seconds
   and seamlessly fall back to a `202` job status resource when work exceeds
   the budget.
3. **Emit `Preference-Applied` and `Vary: Prefer` Whenever Behavior Changes**:
   Make honored preferences explicit in logs and cache keys so intermediaries
   and callers can reason unambiguously about server behavior.
   | Preference Token | Client Intent | Server Response Pattern |
   | --- | --- | --- |
   | **`respond-async`** | Client prefers asynchronous processing over blocking until completion | Server MAY return `202 Accepted` with a status/monitor URL (`Location`) instead of blocking |
   | **`return=minimal`** | Client prefers a minimal response (e.g., `204 No Content`) after a state-changing request | Avoids serializing and transmitting full resource bodies on `PUT`/`PATCH`/`POST` |
   | **`return=representation`** | Client prefers the full updated resource representation in the response body | Saves a follow-up `GET` round-trip when the client needs server-computed fields |
   | **`wait=<delta-seconds>`** | Upper bound (seconds) the client is willing to wait before an async or fallback response | Often combined with `respond-async` (`Prefer: respond-async, wait=10`) |
   | **`handling=strict` / `handling=lenient`** | Advises whether the server should reject minor syntactic/semantic issues or process them leniently | Useful for API migrations and schema-validation strictness toggles |

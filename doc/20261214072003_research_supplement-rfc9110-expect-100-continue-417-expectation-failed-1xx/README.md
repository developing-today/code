# Research Supplement: RFC 9110 Section 10.1.1 -- `Expect: 100-continue`, `417 Expectation Failed` & `1xx` Interim Responses

- **Batch**: `21513-b147` (`code-producer-seat`)
- **Track / Cells**: Track E (`E193`-`E195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP `Expect: 100-continue` negotiation, `417 Expectation Failed`, `100 Continue` vs. `101 Switching Protocols` ordering, and proxy/client `1xx` interim response rules from [RFC 9110: HTTP Semantics (Section 10.1.1)](https://datatracker.ietf.org/doc/html/rfc9110).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `Expect: 100-continue` Purpose & Client Constraints

- **Avoiding Wasted Body Transfers**: Sending `Expect: 100-continue` lets an origin server inspect request headers and immediately return a final error (such as `401 Unauthorized` or `405 Method Not Allowed`) **before** the client transmits a large request body.
- **Body Requirement**: A client **MUST NOT** generate a `100-continue` expectation in a request that does not include a message body.
- **`417 Expectation Failed`**: Returned when an expectation in the `Expect` header field cannot be met by the server (or when a proxy has unambiguous evidence that the next-hop server cannot meet it).

### 2.2 `1xx` Interim Handling & `Upgrade` Ordering

- **Mandatory `100` Before `101`**: If a request includes both an `Upgrade` header and an `Expect: 100-continue` expectation, the server **MUST** send a `100 Continue` interim response **before** sending a `101 Switching Protocols` response.
- **Client & Proxy `1xx` Rules**:
  - Every HTTP client **MUST** be prepared to receive one or more `1xx` interim responses prior to a final response, even when it did not send `Expect: 100-continue` (unexpected `1xx` responses may be ignored by user agents).
  - Proxies **MUST** forward `1xx` responses downstream unless the client connection closed or the proxy itself injected the `Expect: 100-continue` expectation when forwarding the request.

## 3. Architecture & Operational Guardrails

| Hazard                                                                 | Root Cause                                                                                                               | Guardrail                                                                                                                                  |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Upload stalls for ~1 second on every `POST`/`PUT`                      | Client (e.g., `libcurl`) sends `Expect: 100-continue` to an intermediary or server that buffers or delays `100 Continue` | Ensure reverse proxies forward `100 Continue` immediately without buffering, and disable `Expect: 100-continue` for small trusted payloads |
| Request fails with `417 Expectation Failed` on bodyless `GET`/`DELETE` | Middleware or SDK unconditionally attaches `Expect: 100-continue` to all requests                                        | Attach `Expect: 100-continue` only on requests carrying a message body above a size threshold                                              |
| HTTP parser crashes on unexpected `1xx` interim frames                 | Client assumes the first response status line is always the final response                                               | Loop over all `1xx` interim responses (discarding unexpected ones) until a non-`1xx` final status arrives                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9110: HTTP Semantics -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc9110)

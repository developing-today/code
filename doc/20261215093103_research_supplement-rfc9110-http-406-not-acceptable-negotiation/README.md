# RFC 9110 Section 15.5.7: HTTP `406 Not Acceptable`

- **Track / Cells**: Track E (`E262`, `E263`, `E264`)
- **Batch**: `21513-b199` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Proactive Content Negotiation Semantics

RFC 9110 Section 15.5.7 defines `406 (Not Acceptable)` for cases where the target resource has no current representation acceptable to the user agent according to the request's **proactive negotiation header fields** (Section 12.1: `Accept`, `Accept-Language`, `Accept-Encoding`, etc.), and the server is unwilling to supply a default representation:

- **Server discretion (Section 12.4.1)**: When no available representation matches the client's negotiation headers, an origin server is **not required** to send `406`; it may either honor the preference by returning `406` or disregard the header and return a `200` with a default representation (often preferable for human-facing web pages when a client sends a narrow `Accept` list).
- **Available-representation payload**: When returning `406`, the server SHOULD generate response content listing the available representation characteristics and corresponding resource identifiers so the user or user agent can select an appropriate variant. RFC 9110 intentionally does not standardize an automatic selection format for that body.

## 2. Distinction from `415` and Downstream Caching (`Vary`)

- **`406` vs. `415 Unsupported Media Type`**: `406` applies to the **response representation** (the server cannot produce a format matching `Accept*`), whereas `415` applies to the **request payload** (the server cannot process the format declared by the request's `Content-Type` / `Content-Encoding`).
- **Cache safety (`Vary`)**: Endpoints performing proactive content negotiation must include an accurate `Vary` header (for example, `Vary: Accept` or `Vary: Accept, Accept-Encoding`) on negotiated responses so shared caches do not serve a mismatched variant to another client.

## 3. Primary Sources

- RFC 9110 (STD 97) -- HTTP Semantics, Section 15.5.7 (`406 Not Acceptable`) and Section 12 (`Content Negotiation`): https://datatracker.ietf.org/doc/rfc9110/

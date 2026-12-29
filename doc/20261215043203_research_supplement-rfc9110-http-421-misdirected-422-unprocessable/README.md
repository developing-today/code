# Research Supplement: RFC 9110 `421 Misdirected Request` & `422 Unprocessable Content`

- **Batch**: `21513-b190` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E250`-`E252`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/rfc9110/) (Section 15.5.20 `421 Misdirected Request` and Section 15.5.22 `422 Unprocessable Content`), the [MDN Web Docs `421 Misdirected Request` reference](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/421), and the [Pulsetic `422 Unprocessable Content` guide](https://pulsetic.com/errors/422-unprocessable-content/), contrasting connection-level retryable misdirection with deterministic payload validation errors.

## 2. `421 Misdirected Request` & Connection Coalescing (`E250`)

- **Authority/scheme mismatch**: A server returns `421 Misdirected Request` when it is not configured to produce responses for the combination of scheme and authority in the request URI.
- **Wildcard TLS & HTTP/2 reuse**: In practice, `421` arises when an HTTP/2 client coalesces requests for multiple hostnames (e.g., `abc.example.com` and `def.example.com`) onto a single TLS connection covered by a wildcard certificate (`*.example.com`) or shared SAN, and the receiving virtual host or SNI routing layer cannot serve the second hostname on that connection.
- **Safe client recovery**: Unlike most `4xx` errors, a `421` response explicitly permits the client to retry the exact same request over a fresh, separate connection whose SNI matches the target authority.

## 3. `422 Unprocessable Content` vs `400 Bad Request` (`E251`)

- **Standardized rename from WebDAV**: Originally introduced as `422 Unprocessable Entity` in RFC 4918 (WebDAV), RFC 9110 generalized and renamed the status to `422 Unprocessable Content` in 2022.
- **Clear diagnostic boundary**:
  - **`400 Bad Request`**: The request syntax or framing itself is malformed and cannot be parsed (e.g., truncated JSON or invalid HTTP syntax).
  - **`422 Unprocessable Content`**: The request framing and media type parsed cleanly, and the server understood the syntax, but the semantic contents violated schema constraints or domain business rules (e.g., missing required field, invalid email format, negative quantity, or disallowed state transition).

## 4. Client Retry Discipline & `Content-Type` Diagnostics (`E252`)

- **Deterministic failure (never blind-retry `422`)**: Because `422` reflects a deterministic validation failure on the submitted payload, resending the identical payload produces the same error every time; retry middleware must treat `422` as non-retryable while treating `421` as retryable on a new connection.
- **`Content-Type` mismatch trap**: Sending an incorrect `Content-Type` header can cause server frameworks to parse the request body into an empty model and emit `422` listing every required field as missing -- clients should inspect both the `Content-Type` header and the structured field-level error body returned with `422`.

## 5. Actionable Engineering Takeaways

1. **Configure HTTP client pools to retry `421` once on a fresh TCP/TLS connection**: Prevents sporadic failures when talking to CDNs or reverse proxies sharing wildcard TLS certificates across virtual hosts.
2. **Return `422` with structured field-level error details for semantic validation failures and reserve `400` for syntax/parse errors**: Helps API callers immediately distinguish transport/encoding bugs from domain validation rules.
3. **Exclude `422` from automated exponential-backoff retry policies**: Avoids amplifying load and tripping rate limits on permanently invalid payloads.

## 6. References

- [IETF Datatracker: RFC 9110 -- HTTP Semantics](https://datatracker.ietf.org/doc/rfc9110/)
- [MDN Web Docs: `421 Misdirected Request`](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/421)
- [Pulsetic: `422 Unprocessable Content` Semantics and Diagnostics](https://pulsetic.com/errors/422-unprocessable-content/)

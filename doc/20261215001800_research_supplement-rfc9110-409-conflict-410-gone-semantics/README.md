# Research Supplement: RFC 9110 Sections 15.5.10 & 15.5.11 -- `409 Conflict` vs `410 Gone`

- **Batch**: `21513-b181` (`code-producer-seat`)
- **Track / Cells**: Track E (`E238`-`E240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (Sections 15.5.5, 15.5.10, 15.5.11, and 15.5.13) alongside [HTTP Status 409 (Conflict) Guide](https://restfulapi.net/http-status-409-conflict/) and [HTTP Status Codes Reference](https://tools.kaklabs.com/http-status-codes.html), clarifying status-code boundaries, response diagnostics, retry rules, and default cacheability.

## 2. `409 Conflict` Semantics & Boundaries (Section 15.5.10) (`E238`)

- **When to return `409`**: The request itself is well-formed, but cannot be completed because it conflicts with the target resource's current state (for example, creating a duplicate unique key, attempting an invalid state transition such as archiving an already-archived resource, or deleting a parent record with active dependents).
- **Clear boundaries vs adjacent `4xx` codes**:
  - Use **`412 Precondition Failed`** (Section 15.5.13) when a client-supplied conditional header (`If-Match`, `If-Unmodified-Since`) fails.
  - Use **`422 Unprocessable Content`** when field values fail semantic validation independent of concurrent server state.
  - Use **`400 Bad Request`** for malformed syntax.
- **Diagnostic payload**: RFC 9110 advises including enough information in the response body (commonly `application/problem+json` per RFC 9457, including current state or conflicting resource ID) so the user or client can resolve the conflict and submit a corrected request. Do **not** attach `Retry-After` to `409`, because waiting alone does not resolve a state conflict.

## 3. `410 Gone` vs `404 Not Found` (Section 15.5.11) (`E239`)

- **Intentional permanent removal**: `410 Gone` indicates that the target resource is no longer available at the origin server and that this condition is likely to be **permanent**. Use `404 Not Found` (Section 15.5.5) when the server does not know whether the absence is temporary or permanent.
- **Cacheable by default**: Both `410 Gone` and `404 Not Found` are **cacheable by default** under RFC 9110 (whereas `409 Conflict` is not), allowing caches and search crawlers to stop re-requesting permanently retired URIs.

## 4. Client Retry & Timeout-Duplicate Handling (`E240`)

- **Never put `409` or `410` in blind retry loops**: Repeating the identical request unchanged will keep failing. On `409`, clients should `GET` the latest resource state, reconcile or merge changes, and issue a new corrected request.
- **Lost-response `POST` race**: If a `POST` timed out after succeeding on the server, a naive retry may receive `409 Conflict` against the client's own newly created record; use idempotency keys or check via `GET` before treating `409` as a third-party collision.

## 5. Actionable Engineering Takeaways

1. **Return structured `application/problem+json` bodies on `409 Conflict` without `Retry-After`**: Gives callers actionable state details to reconcile and resubmit.
2. **Use `412 Precondition Failed` for failed `If-Match` / ETag checks and `409` for domain-state clashes**: Keeps optimistic concurrency handling unambiguous across HTTP clients.
3. **Emit `410 Gone` only when retirement is permanent**: Because `410` is cacheable by default, premature `410` responses can stick in downstream caches.

## 6. References

- [IETF RFC 9110: HTTP Semantics (Sections 15.5.5, 15.5.10, 15.5.11, 15.5.13)](https://datatracker.ietf.org/doc/html/rfc9110)
- [REST API Tutorial: HTTP Status 409 (Conflict)](https://restfulapi.net/http-status-409-conflict/)
- [HTTP Status Codes Reference (RFC 9110 Cacheability & Meanings)](https://tools.kaklabs.com/http-status-codes.html)

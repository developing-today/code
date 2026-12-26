# RFC 6585 HTTP `428 Precondition Required`: Lost-Update Prevention, `If-Match` Pairing, and Cache Prohibitions

- **Batch**: `21513-b208` (Track E, items `E274`-`E276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [IETF RFC 6585 -- Additional HTTP Status Codes (Section 3: `428 Precondition Required`)](https://httpwg.org/specs/rfc6585.html)
  - [MDN Web Docs -- `428 Precondition Required`](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/428)

## 1. Lost-Update Prevention Semantics (`E274`)

RFC 6585 defines `428 Precondition Required` to indicate that the origin server requires the incoming request to be conditional (typically on state-changing `PUT`, `PATCH`, or `DELETE` requests) to prevent the **lost update** problem:

- Without conditional writes, two clients can both `GET` a resource, modify it locally, and send unconditional `PUT` requests back -- allowing the second write to silently overwrite the first.
- Returning `428 Precondition Required` rejects unconditional mutations up front and instructs the client to supply a precondition header such as `If-Match` carrying the resource's current `ETag`.

## 2. Distinction from `412 Precondition Failed` and Client Recovery (`E275`)

| Status Code                 | Condition                                                                        | Expected Client Action                                                                     |
| --------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `428 Precondition Required` | Required precondition header (e.g., `If-Match`) is **missing** from the request. | Re-read resource (`GET`) to obtain current `ETag`, attach `If-Match`, and resubmit.        |
| `412 Precondition Failed`   | Precondition header was **present**, but did not match current server state.     | Re-fetch latest representation, reconcile concurrent edits, and retry with updated `ETag`. |

- The `428` response body should explicitly name the expected precondition header (for example, `If-Match`) so API clients can diagnose why the write was rejected.
- Servers enforcing `428` must emit stable `ETag` validators on `GET` responses; otherwise clients cannot satisfy the conditional requirement.

## 3. Caching Prohibition and Security Optionality (`E276`)

- **Cache prohibition**: Per RFC 6585 Section 3, responses with the `428` status code **MUST NOT** be stored by a cache.
- **Server optionality**: Per RFC 6585 Section 7.1, `428` is optional for origin servers; clients cannot assume a server will emit `428` to protect against lost updates and should proactively send `If-Match` whenever performing read-modify-write cycles on ETag-bearing resources.

## 4. API Design Checklist

- Enforce `428 Precondition Required` on optimistic-concurrency write endpoints when `If-Match` is omitted, and return `412 Precondition Failed` when `If-Match` is stale.
- Verify client retry middleware preserves `If-Match` headers rather than stripping conditional headers on retry.
  | Status Code | Condition | Expected Client Action |
  | --- | --- | --- |
  | `428 Precondition Required` | Required precondition header (e.g., `If-Match`) is **missing** from the request. | Re-read resource (`GET`) to obtain current `ETag`, attach `If-Match`, and resubmit. |
  | `412 Precondition Failed` | Precondition header was **present**, but did not match current server state. | Re-fetch latest representation, reconcile concurrent edits, and retry with updated `ETag`. |

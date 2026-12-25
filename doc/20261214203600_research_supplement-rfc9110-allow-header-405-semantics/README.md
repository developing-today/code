# Research Supplement: RFC 9110 Section 10.2.1 `Allow` Header & `405 Method Not Allowed`

- **Batch**: `21513-b174` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E229`-`E231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (Sections 9.1, 10.2.1, 15.1, and 15.5.6) alongside [HTTP Status 405 (Method Not Allowed) guidance](https://restfulapi.net/http-status-405-method-not-allowed/), detailing the `Allow` response header contract, proxy non-modification rules, heuristic caching traps, and exact status-code boundaries between `405`, `501`, `404`, and `403`.

## 2. Mandatory `Allow` Header & Empty-Value Semantics (`E229`)

- **Required on every `405` response**: Per RFC 9110 Section 15.5.6, an origin server generating a `405 (Method Not Allowed)` response MUST include an `Allow` header field listing the target resource's currently supported methods (for example, `Allow: GET, HEAD, POST`).
- **Empty `Allow` header**: Per RFC 9110 Section 10.2.1, an empty `Allow:` value is valid and explicitly signals that the target resource currently allows **no** methods at all (for instance, when a resource is temporarily disabled by configuration).
- **Dynamic method sets & proxy immutability**: The set of allowed methods for a resource may change over time, and intermediaries/proxies MUST NOT modify the `Allow` header field so clients observe the origin server's actual method capabilities.

## 3. Status-Code Boundaries: `405` vs `501`, `404`, `403`, `409` (`E230`)

- **`405 Method Not Allowed` vs `501 Not Implemented` (Section 9.1 / 15.6.2)**: Return `501` when the server does not recognize or support the request method anywhere (server-wide); return `405` when the method is recognized by the server but not permitted on the specific target resource.
- **`405` vs `404 Not Found`**: Return `404` when the resource route itself does not exist; return `405` when the route exists but rejects that HTTP verb.
- **`405` vs `403 Forbidden` & `409 Conflict`**: Use `403` when the method is valid for the resource but disallowed for the caller's permissions, and `409` when the method is allowed but blocked by current resource state (e.g., deleting a parent record with active children).

## 4. Heuristic Caching & CORS Preflight Pitfalls (`E231`)

- **Heuristic cacheability (Section 15.1)**: Because RFC 9110 classifies `405` as heuristically cacheable by default, shared caches may retain a `405` response even when no explicit freshness headers are present. If a resource's allowed methods are expected to change (e.g., during feature rollouts), emit `Cache-Control: no-store` alongside `405`.
- **CORS `OPTIONS` preflight & redirect verb changes**: Returning `405` to a browser's cross-origin `OPTIONS` preflight surfaces as an opaque CORS failure in client scripts rather than a readable `405`. Similarly, `301`/`302` redirects that rewrite `POST` to `GET` can trigger unexpected `405` errors on `POST`-only targets (use `308 Permanent Redirect` to preserve the method).

## 5. Actionable Engineering Takeaways

1. **Always emit an accurate `Allow` header from router-level `405` handlers**: Enables automated clients and API consumers to inspect supported verbs rather than guessing or retrying in loops.
2. **Send `Cache-Control: no-store` on dynamic `405` responses**: Prevents CDN or proxy heuristic caching from serving stale `405` errors after new methods are enabled.
3. **Distinguish `501` (unknown verb) from `405` (known verb, unsupported on route) and `404` (unknown route)**: Keeps API gateway telemetry and client retry logic clean.

## 6. References

- [IETF RFC 9110: HTTP Semantics (Sections 9.1, 10.2.1, 15.1, 15.5.6)](https://datatracker.ietf.org/doc/html/rfc9110)
- [REST API Tutorial: HTTP Status 405 (Method Not Allowed)](https://restfulapi.net/http-status-405-method-not-allowed/)

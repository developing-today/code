# Research Supplement: RFC 5861 -- HTTP Cache-Control Extensions for Stale Content

- Track / Cells: Track C (C454-C456)
- Batch: 21513-b343 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [RFC 5861: HTTP Cache-Control Extensions for Stale Content](https://www.rfc-editor.org/info/rfc5861/)
- Related Standard: [RFC 9111: HTTP Caching](https://www.rfc-editor.org/info/rfc9111/)

## Purpose and Caching Context

Published in May 2010 by Mark Nottingham (Informational), RFC 5861 defines two `Cache-Control` response extension directives that explicitly authorize HTTP caches to serve stale stored responses under bounded conditions, complementing core HTTP caching rules (now specified in RFC 9111). Under RFC 9111, a cache must not generate a stale response unless it is disconnected or serving stale content is explicitly permitted by the client, the origin server (for example via RFC 5861 directives), or an out-of-band contract.

## Defined Cache-Control Extensions

1. **`stale-while-revalidate=<delta-seconds>` (Section 3)**:
   - Indicates that after a response becomes stale, a cache may immediately return the stale representation for up to the specified number of seconds while asynchronously revalidating the entry in the background with the origin server.
   - Trades bounded staleness for lower tail latency by hiding origin revalidation round trips from client requests.
2. **`stale-if-error=<delta-seconds>` (Section 4)**:
   - Indicates that when an origin error occurs during revalidation or upstream retrieval, a cache may serve a stale stored response for up to the specified number of seconds past expiration rather than surfacing the error directly to the client.
   - Improves availability during transient origin outages while bounding how long stale content can be served.

## Interaction with Core HTTP Caching (RFC 9111)

- Both directives operate within the broader RFC 9111 cache-reuse checks: target URI matching, method allowance, `Vary` header field matching, and `no-cache` validation rules still govern whether a stored response is eligible.
- Revalidation uses conditional requests carrying validators (`Last-Modified` / `If-Modified-Since` and `ETag` / `If-None-Match`) synthesized from the stored response's cache key.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `62e56de6369d992b701800d5f8236aa4639dd336`.

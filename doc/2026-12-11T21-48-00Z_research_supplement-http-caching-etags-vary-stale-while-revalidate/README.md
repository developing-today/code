# Research Supplement: HTTP Caching, ETags, `stale-while-revalidate`, and `Vary` Safety (Track C: C43-C45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C43 RFC 9111 HTTP caching semantics, strong vs. weak ETags, and immutable content-addressed assets, C44 RFC 5861 stale-while-revalidate and stale-if-error request coalescing, C45 Vary header pitfalls, private/no-store rules for capability-gated responses, and cache-poisoning prevention)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID serves both immutable content-addressed blobs/assets and private, capability-gated dynamic documents over HTTP. Misconfigured `Cache-Control` or `Vary` headers either force redundant full-body transfers on every page load or catastrophically leak one user's private document through a shared reverse proxy:

1. How do content-addressed immutable assets (`Cache-Control: public, max-age=31536000, immutable`) and ETag conditional requests (`If-None-Match` -> `304 Not Modified`) minimize bandwidth cleanly?
2. How do `stale-while-revalidate` and `stale-if-error` (RFC 5861) hide origin revalidation latency and prevent thundering herds?
3. What `Cache-Control` and `Vary` invariants prevent shared CDN/proxy cache leaks and cache-poisoning bugs on authenticated endpoints?

## 2. Primary Source Findings

### 2.1 RFC 9111 Caching, Strong vs. Weak ETags, and Immutable Assets (C43)

RFC 9111 (HTTP Caching) and RFC 9110 (HTTP Semantics) define two complementary freshness mechanisms (see [RFC 9111: HTTP Caching](https://datatracker.ietf.org/doc/html/rfc9111), [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110), and [MDN: Cache-Control Header](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cache-Control)):

- **Content-addressed immutability**: Any URL keyed by its cryptographic digest (e.g., `/blobs/<blake3_hash>` or hashed JS/CSS bundles) can safely declare `max-age=31536000, immutable` (with `public` only if unauthenticated, or `private` if capability-gated), eliminating even conditional round trips for the lifetime of the browser cache.
- **Strong vs. weak ETags**: Strong ETags (`"abc123"`) guarantee byte-for-byte equivalence (required for `Range` requests and `If-Match` optimistic concurrency writes), while weak ETags (`W/"abc123"`) indicate semantic equivalence (e.g., when gzip/brotli compression varies dynamically on the fly).

### 2.2 `stale-while-revalidate` and `stale-if-error` (RFC 5861) (C44)

RFC 5861 introduces `stale-while-revalidate=<seconds>` and `stale-if-error=<seconds>` extensions to `Cache-Control` (see [RFC 5861: HTTP Cache-Control Extensions for Stale Content](https://datatracker.ietf.org/doc/html/rfc5861)).

- **Latency hiding**: When a cached public document expires, a cache can immediately serve the slightly stale copy while asynchronously triggering a single background revalidation against the origin -- keeping p99 latency flat and avoiding cache-stampede thundering herds.
- **Resilience**: `stale-if-error` allows CDNs and browsers to serve the last known-good representation during brief origin 5xx hiccups or deployments.

### 2.3 `Vary` Pitfalls and Private/Capability-Gated Safety (C45)

The `Vary` response header tells shared caches which request headers change the response representation (see [MDN: Vary Header](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Vary)).

- **Never rely on `Vary: Cookie` or `Vary: Authorization` for safety**: Authenticated or capability-gated responses must explicitly emit `Cache-Control: private, no-store` (or `private, no-cache` when browser-only ETag revalidation is desired) so intermediate reverse proxies and CDNs never store or cross-serve them.
- **Cardinality and poisoning**: Always include `Vary: Accept-Encoding` when compressing responses, avoid `Vary: User-Agent` (which fragments shared caches into thousands of entries), and never let unkeyed headers (like `X-Forwarded-Host` or `X-Original-URL`) influence response links or redirects in cached responses.

## 3. Design Implications for ID

| Endpoint Class                     | Recommended `Cache-Control` / `ETag` Policy                     | Guardrail                                                                    |
| :--------------------------------- | :-------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| Public hashed static assets        | `public, max-age=31536000, immutable` + `Vary: Accept-Encoding` | URL must change whenever bytes change                                        |
| Public mutable pages / feeds       | `public, max-age=60, stale-while-revalidate=300` + ETag         | Never include user-specific state or CSRF tokens in public-cached HTML       |
| Authenticated / private docs       | `private, no-cache` + strong ETag (`If-None-Match` -> `304`)    | Browser revalidates cheaply without shared proxies ever caching private data |
| Sensitive secrets / auth endpoints | `private, no-store`                                             | Prevents disk/proxy persistence of tokens, keys, or auth callbacks           |

## 4. Open Questions and Follow-Up Hooks

- Should ID's Axum HTTP middleware enforce a default `Cache-Control: private, no-store` on all routes unless an endpoint explicitly opts into a tighter public or `private, no-cache` caching policy?
- Can ID's content-addressed blob endpoints reuse the BLAKE3 blob hash directly as a strong HTTP `ETag` for zero-cost `If-None-Match` / `If-Range` support?

## 5. Primary Sources

1. [RFC 9111: HTTP Caching](https://datatracker.ietf.org/doc/html/rfc9111)
2. [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110)
3. [RFC 5861: HTTP Cache-Control Extensions for Stale Content](https://datatracker.ietf.org/doc/html/rfc5861)
4. [MDN: `Cache-Control` Header](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cache-Control)
5. [MDN: `Vary` Header](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Vary)
   | Endpoint Class | Recommended `Cache-Control` / `ETag` Policy | Guardrail |
   | :--- | :--- | :--- |
   | Public hashed static assets | `public, max-age=31536000, immutable` + `Vary: Accept-Encoding` | URL must change whenever bytes change |
   | Public mutable pages / feeds | `public, max-age=60, stale-while-revalidate=300` + ETag | Never include user-specific state or CSRF tokens in public-cached HTML |
   | Authenticated / private docs | `private, no-cache` + strong ETag (`If-None-Match` -> `304`) | Browser revalidates cheaply without shared proxies ever caching private data |
   | Sensitive secrets / auth endpoints | `private, no-store` | Prevents disk/proxy persistence of tokens, keys, or auth callbacks |

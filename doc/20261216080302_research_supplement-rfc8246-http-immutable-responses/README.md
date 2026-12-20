# RFC 8246: HTTP Immutable Responses (`Cache-Control: immutable`)

- **Batch**: `21513-b242` (`code-producer-seat`)
- **Track / Cells**: Track E (`E319`-`E321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Problem Addressed

HTTP freshness lifetimes (`max-age`, `Expires`) allow clients and shared caches to reuse stored responses without contacting the origin. However, user-initiated page reloads historically caused browsers to issue conditional revalidation requests (`If-None-Match` / `If-Modified-Since`) even for fresh, versioned static assets (such as content-hashed CSS, JS, and fonts), producing unnecessary `304 Not Modified` round trips that delay rendering and add origin/CDN load.

RFC 8246 (P. McManus, September 2017) defines the `immutable` response `Cache-Control` extension so an origin server can declare that the representation of a resource will not change during the response's freshness lifetime.

## 2. Normative Semantics

```http
Cache-Control: public, max-age=31536000, immutable
```

1. **Scope limited to freshness lifetime**: `immutable` applies **only** while the stored response is fresh. Once the response becomes stale, clients and caches SHOULD revalidate it normally as if `immutable` were absent.
2. **Skipping conditional revalidation**: During the freshness lifetime, clients can safely skip conditional revalidation requests (including on normal reloads) unless the user triggers an explicit force reload (typically signaled by `Cache-Control: no-cache`).
3. **Syntax rules**: `immutable` takes no arguments; any attached arguments have no meaning and MUST be ignored. Multiple occurrences are equivalent to one.
4. **Request no-op**: Placing `immutable` in an HTTP request `Cache-Control` header has no effect.
5. **Delimited responses**: Clients SHOULD ignore `immutable` on responses lacking a strong indication of complete response length (such as responses delimited solely by connection close).

## 3. Intermediary and Proxy Behavior

RFC 8246 Section 2.1 extends the same semantics to proxy caches:

- Proxies SHOULD skip conditionally revalidating fresh `immutable` responses unless the downstream client explicitly requests validation (for example, via a `no-cache` request directive).
- When a proxy bypasses upstream revalidation using `immutable`, it may respond with `304` or `200` to the requesting client according to the client's request headers.

## 4. Operational Pattern and Security Considerations

- **Content-hashed URLs only**: Pair `max-age=31536000, immutable` strictly with fingerprinted/content-addressed URLs (e.g., `app.9f1c2d4e.css`) where every content revision changes the URL. Applying `immutable` to unversioned paths (like `style.css` or HTML entry points) traps returning visitors on stale assets until freshness expires.
- **Soft-pinning risk (Section 3)**: `immutable` acts as a form of soft pinning. If a corrupted or erroneous response is served with a long `max-age` and `immutable`, cache corruption is amplified because normal reloads will not heal it; never emit `immutable` on error responses.

## 5. Sources

- RFC 8246: HTTP Immutable Responses: https://www.rfc-editor.org/info/rfc8246/
- IETF Datatracker Draft Archive (`draft-ietf-httpbis-immutable-02`): https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-immutable-02

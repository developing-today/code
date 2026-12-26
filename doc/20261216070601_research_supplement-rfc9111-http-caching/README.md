# Research Supplement: RFC 9111 HTTP Caching (E316-E318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track E (`E316`-`E318`)
- **Batch / Seat**: `21513-b240` (`code-producer-seat`)
- **Primary Sources**:
  - RFC 9111: HTTP Caching (June 2022): https://www.rfc-editor.org/info/rfc9111/
  - MDN Web Docs -- HTTP Caching: https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Caching
  - RFC 9111 `Cache-Control` Directives Reference: https://safeguard.sh/resources/blog/http-cache-control-directives-cheat-sheet

## 1. Cache Types, Freshness, and `Age`

RFC 9111 distinguishes **private caches** (single-user browser caches) from **shared caches** (CDNs and reverse proxies serving multiple users). Stored responses transition from **fresh** to **stale** based on elapsed `Age` relative to freshness lifetime:

- **`max-age` vs. `Expires`**: `Cache-Control: max-age=<seconds>` specifies relative freshness lifetime and takes precedence over the older absolute-timestamp `Expires` header, avoiding clock-skew bugs. Shared caches propagate elapsed residence time via the `Age` header so downstream caches compute remaining freshness (`max-age - Age`).
- **Heuristic caching**: When explicit freshness headers are absent (for example, `Last-Modified` is present without `Cache-Control`), caches may compute a heuristic freshness lifetime (commonly ~10% of the time since `Last-Modified`). A cache without a clock MUST revalidate stored responses on every use.

## 2. Essential `Cache-Control` Response Directives

RFC 9111 standardizes response directives including `max-age`, `s-maxage`, `no-cache`, `no-store`, `must-revalidate`, `must-understand`, `no-transform`, `private`, `proxy-revalidate`, and `public`:

- **`no-store`**: Prohibits any cache from storing any part of the request or response (required for sensitive or per-user confidential payloads).
- **`no-cache`**: Permits storing the response, but requires revalidation with the origin server before reuse -- it does _not_ mean "do not store."
- **`private` vs. `public` / `s-maxage`**: `private` restricts storage to single-user caches; `s-maxage` overrides `max-age` specifically for shared caches.

## 3. Secondary Cache Keys with `Vary` (Section 4.1)

When a stored response carries a `Vary` header field, a cache MUST NOT reuse that response without revalidation unless every nominated request header field matches after whitespace normalization, header-line combining, and semantic normalization (such as case-folding where case-insensitive):

- An absent header matches only another request where that header is also absent.
- `Vary: *` always fails to match and effectively forces revalidation/origin fetch.
- When multiple stored responses match, caches may rank by preference (e.g., `Accept` qvalues) or select the most recent response by `Date`, preferring responses with a valid `Vary` header over default responses that mistakenly omitted `Vary`.

## 4. Spec-Gen Design Implications

1. **Explicit `Cache-Control` everywhere**: API specs should never rely on heuristic caching; explicitly declare `no-store` for authenticated user data or `public, max-age=..., s-maxage=...` for cacheable representations.
2. **Consistent `Vary` on negotiated endpoints**: Any endpoint varying output by `Accept`, `Accept-Encoding`, or `Accept-Language` must include the same `Vary` header on both default and non-default responses.

- **`no-cache`**: Permits storing the response, but requires revalidation with the origin server before reuse -- it does _not_ mean "do not store."

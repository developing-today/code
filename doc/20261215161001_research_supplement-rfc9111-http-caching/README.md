# RFC 9111: HTTP Caching (Freshness, `Vary` Cache Keys, and Revalidation)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b213` / Track E (`E280`-`E282`)
- **Primary References**:
  - R. Fielding, M. Nottingham, J. Reschke, _HTTP Caching_, IETF RFC 9111, Internet Standard, June 2022 (`https://www.rfc-editor.org/info/rfc9111/`, obsoletes RFC 7234).
  - MDN Web Docs, _HTTP caching_ (`https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Caching`).

## 1. Cache Taxonomy and Freshness Model

RFC 9111 distinguishes two primary cache classes: **private caches** (dedicated to a single user agent) and **shared caches** (intermediaries such as CDNs or reverse proxies serving multiple clients). Every stored response is either **fresh** or **stale** based on comparing its calculated **Age** (elapsed time since generation, propagated downstream via the `Age` header) against its freshness lifetime:

1. **Explicit Freshness (`Cache-Control: max-age` vs `Expires`)**: Relative `max-age=<seconds>` takes precedence over legacy absolute `Expires` timestamps, avoiding clock-skew and date-parsing defects.
2. **Heuristic Freshness**: When no explicit freshness lifetime is provided on a cacheable response (e.g., `200 OK` with `Last-Modified` and `Date`), a cache may compute a heuristic lifetime (commonly ~10% of the time elapsed since `Last-Modified`).
3. **Clockless Caches**: A cache without a reliable clock MUST revalidate stored responses upon every use.

## 2. Calculating Cache Keys with `Vary` (Section 4.1)

- When a stored response contains a `Vary` header field, a cache MUST NOT reuse that response without revalidation unless every nominated request header field matches between the stored request and the incoming request.
- Header matching permits combining multiple lines with the same field name, adjusting optional whitespace, and applying specification-defined normalization (such as case normalization or order-insensitive list reordering). An absent header matches only another absent header.
- **`Vary: *` Always Fails to Match**: A stored response with `Vary` containing `*` can never satisfy a subsequent request without revalidation.
- **Selecting Among Matches**: When multiple stored responses match, a cache may rank preferences (e.g., `qvalues` on `Accept`) or select the most recent response by `Date`. If one stored response omits `Vary`, caches SHOULD prefer the most recent stored response carrying a valid `Vary` header.

## 3. Stale Responses and Conditional Validation (Sections 4.2.4 and 4.3)

- **Prohibition on Unpermitted Stale Responses**: Per RFC 9111 Section 4.2.4, a cache MUST NOT generate a stale response unless it is disconnected or doing so is explicitly permitted by the client or origin server. `Cache-Control: must-revalidate` forbids serving stale responses after expiry.
- **Validators**: Origin servers emit strong or weak entity tags in `ETag` (and timestamps in `Last-Modified`); caches revalidate stale entries by forwarding conditional requests with `If-None-Match` (receiving `304 Not Modified` to refresh metadata or `200 OK` with a new representation).

## 4. Spec-Gen and Verification Implications

- HTTP caching specs should explicitly model cache class (`private` vs `shared`), `Vary` header normalization rules, `Vary: *` non-match semantics, `Age` accumulation, and `must-revalidate` precedence over stale-serving extensions.

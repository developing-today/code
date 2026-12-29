# Track C Supplement (C100-C102): RFC 9211 Cache-Status HTTP Response Header Field

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Standards) -- `C100`, `C101`, `C102`
- **Created**: 2026-12-12T20:19:00Z

## 1. Scope & Motivation

For decades, CDNs and reverse proxies emitted ad-hoc, vendor-specific headers
(`X-Cache`, `CF-Cache-Status`, `X-Cache-Hits`) with inconsistent semantics when
requests traversed multiple caching tiers. RFC 9211 (June 2022) standardizes
the `Cache-Status` HTTP response header as an RFC 8941 Structured Fields List,
providing an ordered, machine-parseable trace of how each cache hop handled a
response.

## 2. Structured List Format & Core Parameters (`C100`)

Each list member names a cache (`Token` or `String`) followed by parameters;
hops appear in order from **closest to origin** to **closest to client**:

```http
Cache-Status: OriginCache; hit; ttl=1100, "CDN Edge"; fwd=uri-miss; collapsed; stored
```

| Parameter        | Type                                                                                       | Semantics                                                                                                                            |
| ---------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| **`hit`**        | Boolean                                                                                    | Response was satisfied from cache (mutually exclusive with `fwd`)                                                                    |
| **`fwd`**        | Token (`bypass`, `method`, `uri-miss`, `vary-miss`, `miss`, `request`, `stale`, `partial`) | Request was forwarded toward the origin, ordered from most specific to least specific reason                                         |
| **`fwd-status`** | Integer                                                                                    | HTTP status code returned by the upstream/origin (e.g., `fwd=stale; fwd-status=304` for successful revalidation)                     |
| **`ttl`**        | Integer (seconds)                                                                          | Remaining freshness lifetime (negative values such as `ttl=-412` denote a stale hit)                                                 |
| **`stored`**     | Boolean                                                                                    | Indicates whether the forwarded response was stored in the cache                                                                     |
| **`collapsed`**  | Boolean                                                                                    | Indicates whether the forwarded request was coalesced with another in-flight request (`collapsed=?0` if attempted but not collapsed) |

## 3. Diagnosing Multi-Tier Cache Behavior (`C101`)

- **Distinguishing `uri-miss` vs `vary-miss`**: A `vary-miss` signals that a
  cached entry matched the request URI but failed `Vary` header selection
  (e.g., unnormalized `Accept-Encoding` or cookie-bearing `Vary` fragmentation),
  immediately pinpointing cache-key cardinality bugs that legacy `X-Cache: MISS`
  headers hid.
- **Request Collapsing & Stale Revalidation**: Observing
  `fwd=stale; fwd-status=304` confirms conditional revalidation succeeded
  without transferring a full payload, while `fwd=uri-miss; collapsed` confirms
  thundering-herd request coalescing engaged.

## 4. Operational Best Practices (`C102`)

- **Avoid Leaking Internal Topology**: Never expose internal hostnames or
  private key material in cache identifiers or custom `key` parameters on
  publicly facing responses; use opaque tier names (e.g., `EdgeCache`,
  `OriginShield`).
- **Standardize Telemetry Parsing on Structured Fields**: Parse `Cache-Status`
  with an RFC 8941 Structured Fields parser rather than regexes so quoted cache
  names, boolean `?0` parameters, and multi-header concatenation combine cleanly.

## 5. Primary References

- RFC 9211 -- The Cache-Status HTTP Response Header Field (IETF Standards Track, June 2022):
  https://www.rfc-editor.org/info/rfc9211/

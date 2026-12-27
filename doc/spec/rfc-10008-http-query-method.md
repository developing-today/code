# RFC 10008: The HTTP QUERY Method

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10008/
- **RFC Number**: 10008
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: HTTPBIS / WIT (Web and Internet Transport)
- **Publication Date**: June 2026
- **DOI**: 10.17487/RFC10008
- **Authors**: J. Reschke (greenbytes GmbH), J.M. Snell (Cloudflare), M. Bishop (Akamai)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Motivation

RFC 10008 defines the HTTP `QUERY` request method as a safe, idempotent, and
cacheable mechanism for querying a target resource when the query expression
is carried in request content rather than encoded in the request target URI.

Prior HTTP practice relied either on `GET` with query parameters or on `POST`
for complex queries:

- `GET` encodes parameters in the URI, exposing sensitive query expressions to
  server access logs, intermediary logs, and browser history, and risking
  URI length limits (RFC 9110 recommends supporting at least 8000 octets).
- `POST` carries request content safely out of the URI, but is neither safe
  nor idempotent and has restricted caching semantics, preventing automatic
  retries and shared-cache reuse.

`QUERY` combines request-body query payloads with `GET`-like safety,
idempotency, and cacheability.

## 2. Method Semantics and Properties

| Property        | Value    | Normative Consequence                                                                |
| --------------- | -------- | ------------------------------------------------------------------------------------ |
| Safe            | yes      | Server MUST NOT perform state-changing side effects on behalf of the client.         |
| Idempotent      | yes      | Repeating an identical `QUERY` request has the same intended effect; safe for retry. |
| Cacheable       | yes      | Responses MAY be stored and reused when cache-key rules are satisfied.               |
| Request Content | expected | Payload defines the query; interpreted according to `Content-Type`.                  |

### 2.1 Media Types and Error Handling (Section 2.1)

A server handling `QUERY` MUST NOT perform content sniffing to guess the query
media type.

- Missing or inconsistent `Content-Type` header: server MUST fail the request
  with `400 Bad Request`.
- Unsupported media type, or a media type that lacks defined `QUERY` semantics
  on the target resource: server MUST respond with `415 Unsupported Media Type`
  and MAY include an `Accept-Query` header field advertising supported formats.
- Valid media type and syntax, but semantically unprocessable query: server
  responds with `422 Unprocessable Content`.
- Unsupported response representation requested via `Accept`: server responds
  with `406 Not Acceptable`.

### 2.2 Equivalent Resource, `Content-Location`, and `Location` (Sections 2.2-2.4)

RFC 10008 distinguishes two response URI headers in `2xx` responses:

- `Content-Location`: identifies a URI where the specific representation of
  the query result can be retrieved via `GET`.
- `Location`: identifies an **equivalent resource** URI that allows the client
  to repeat the same query via `GET` without resending the `QUERY` payload.

### 2.3 Redirects (Section 2.5)

- `301 Moved Permanently`, `302 Found`, `307 Temporary Redirect`, and
  `308 Permanent Redirect` preserve the `QUERY` method and request content.
  The historical `POST`-to-`GET` rewrite exception for `301`/`302` does NOT
  apply to `QUERY`.
- `303 See Other` redirects the client to perform a `GET` on the `Location`
  URI (indirect response pattern).

### 2.4 Conditional Requests, Caching, and Ranges (Sections 2.6-2.8)

- **Conditionals**: Conditional headers (`If-None-Match`, `If-Modified-Since`,
  etc.) apply to the selected representation of the equivalent resource.
- **Caching**: A cache storing a `QUERY` response MUST incorporate the
  request content and relevant content metadata (such as `Content-Type`) into
  the cache key. Caches MAY normalize request content before key computation
  (for example, decoding `Content-Encoding` or canonicalizing `+json` or other
  media-type syntax); `Cache-Control: no-transform` is advisory for query
  normalization.
- **Range Requests**: Byte-range semantics follow `GET`, although query-native
  pagination (for example, SQL `FETCH FIRST`) is typically preferred by APIs.

## 3. The `Accept-Query` Header Field (Section 3)

`Accept-Query` advertises which query media types a resource supports for
`QUERY` requests.

- **Syntax**: RFC 9651 Structured Field List whose items are Tokens or Strings
  representing media ranges without inline parameters. Media-type parameters
  are carried as Structured Field Parameters on the corresponding list item.
- **Wildcards**: Limited strictly to `*/*` and `type/*` (subtype wildcard).
- **Ordering**: Item order is insignificant; clients MUST NOT treat list
  order as a server preference ranking.
- **Scope**: Applies to all URIs sharing the same path on the origin, ignoring
  the URI query component.

## 4. Security and Cross-Origin Considerations (Section 4)

- **Sensitive Data Leakage**: When generating `Location` or `Content-Location`
  URIs for equivalent or result resources, servers MUST avoid embedding
  sensitive query content directly in the URI where it could be logged or
  leaked via `Referer`.
- **CORS**: `QUERY` is NOT a CORS-safelisted method; browser cross-origin
  requests require a CORS preflight (`OPTIONS`) check.

## 5. IANA Registrations (Section 5)

| Registry                 | Entry          | Key Fields                                                         |
| ------------------------ | -------------- | ------------------------------------------------------------------ |
| HTTP Method Registry     | `QUERY`        | Safe: `yes`, Idempotent: `yes`, Reference: RFC 10008               |
| HTTP Field Name Registry | `Accept-Query` | Status: `permanent`, Structured Type: `List`, Reference: RFC 10008 |

## 6. Implementation Checklist for `developing-today/code`

1. Reject `QUERY` requests lacking a valid `Content-Type` with `400` without
   sniffing.
2. Return `415` with `Accept-Query` (Structured Field List) for unsupported
   query media types, `422` for semantic query errors, and `406` for
   unacceptable response formats.
3. Preserve `QUERY` across `301`/`302`/`307`/`308` redirects and switch to
   `GET` only on `303`.
4. Include normalized request content and content metadata in HTTP cache keys
   when caching `QUERY` responses.
5. Enforce CORS preflight handling and avoid placing sensitive query terms
   into `Location` or `Content-Location` URIs.

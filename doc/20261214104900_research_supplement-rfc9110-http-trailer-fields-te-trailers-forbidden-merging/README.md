# Research Supplement: RFC 9110 HTTP Trailer Fields & `TE: trailers`

- **Batch**: `21513-b154` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E202`-`E204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110 (HTTP Semantics)](https://datatracker.ietf.org/doc/rfc9110/) ([HTML edition](https://datatracker.ietf.org/doc/html/rfc9110)) for HTTP trailer fields, the `Trailer` declaration header, the hop-by-hop `TE: trailers` request header (Section 10.1.4), safe merging semantics, and forbidden trailer field categories.

## 2. `Trailer` Declaration and `TE: trailers` Signaling (`E202`)

Trailer fields carry metadata generated dynamically while streaming a message body (such as digital signatures, message integrity digests, or RPC status codes like `grpc-status`):

- **`Trailer` header**: Senders SHOULD list the field names that may appear in the trailer section inside the `Trailer` header field so recipients know which fields to expect after the body.
- **`TE: trailers` (Section 10.1.4)**: A client sends `TE: trailers` (a hop-by-hop header that must also be nominated in `Connection: TE` on HTTP/1.1) to indicate that it is willing to accept trailer fields in a chunked transfer-coded response.
- **Transport framing**: In HTTP/1.1, trailers are only carried at the end of a `Transfer-Encoding: chunked` body; in HTTP/2 (RFC 9113) and HTTP/3 (RFC 9114), trailers are transmitted in a trailing `HEADERS` frame with `END_STREAM` set (and HTTP/2 restricts `TE` to the single value `trailers`).

## 3. Forbidden Trailer Fields and Safe Merging (`E203`)

RFC 9110 restricts which fields may be sent in trailers and how recipients may merge them into the main header section:

- **Forbidden categories**: Senders MUST NOT generate trailer fields for message framing (`Transfer-Encoding`, `Content-Length`), routing (`Host`), request modifiers (`Cache-Control`, `Max-Forwards`, `TE`), authentication (`Authorization`, `Set-Cookie`), or response control data (`Age`, `Expires`, `Date`, `Location`, `Retry-After`, `Vary`, `Warning`), or `Content-Encoding`/`Content-Type`/`Content-Range`.
- **Safe merging**: Recipients and intermediaries may only merge trailer field values into the header section when the field definition explicitly allows trailer use and merging is safe; unknown or disallowed trailer fields must be ignored or discarded rather than overwriting security-sensitive headers.

## 4. Intermediary & Proxy Failure Modes (`E204`)

- **Silent trailer stripping**: Proxies that buffer and re-emit responses with `Content-Length` instead of chunked encoding (or downgrade HTTP/2 to HTTP/1.1 without `TE: trailers`) frequently drop trailers, breaking protocols like gRPC that depend on `grpc-status` in trailers.
- **Header-injection via naive merging**: Merging unvalidated trailers into a request/response header map after middleware authorization checks can bypass routing or access controls if forbidden fields are not filtered first.

## 5. Actionable Engineering & Lint Takeaways

1. **Always enforce a strict trailer allowlist before merging trailers into header maps**: Never let trailer fields overwrite framing, routing, caching, or authentication headers.
2. **Send `TE: trailers` (and `Connection: TE` on HTTP/1.1) on clients that consume streaming trailers**: Ensure intermediaries preserve trailer sections across hops.
3. **Verify proxy end-to-end trailer preservation in integration tests for gRPC and streaming integrity checks**: Catch silent trailer stripping before production rollouts.

## 6. References

- [IETF Datatracker: RFC 9110 - HTTP Semantics](https://datatracker.ietf.org/doc/rfc9110/)
- [IETF Datatracker: RFC 9110 HTML](https://datatracker.ietf.org/doc/html/rfc9110)

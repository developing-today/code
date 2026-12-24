# Research Supplement: RFC 9110 Section 10.1.4 -- `TE` Header & `trailers` Negotiation

- **Batch**: `21513-b172` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E226`-`E228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics, Section 10.1.4 (`TE`)](https://datatracker.ietf.org/doc/html/rfc9110) and [HTTP.DEV: `TE` Header Reference](https://http.dev/te), detailing how clients advertise acceptable transfer codings and trailer-field support on a connection hop, how `Connection: TE` interacts with proxies, and why HTTP/2 and HTTP/3 permit only `TE: trailers`.

## 2. Transfer-Coding Directives & `q`-Value Weighting (`E226`)

- **Transfer-level negotiation**: Sent by a client, `TE` advertises which transfer codings (beyond `chunked`) the client is willing to accept in a response (`gzip`, `deflate`, `compress`), optionally ranked with `q` quality values in `[0, 1]` (default `1` when omitted; `0` means unacceptable).
- **`trailers` directive**: The special `trailers` token indicates the client accepts `Trailer` fields in a chunked transfer encoding. Unlike transfer codings, `trailers` does **not** participate in `q`-value preference ranking (e.g., `TE: trailers, deflate;q=0.5`).

## 3. Hop-by-Hop Semantics & `Connection: TE` Requirement (`E227`)

- **Mandatory `Connection: TE` in HTTP/1.1**: Because `TE` applies strictly to the immediate connection hop, RFC 9110 Section 10.1.4 states that a sender of `TE` `MUST` also send a `"TE"` connection option inside the `Connection` header field (`Connection: TE`) so HTTP/1.1 intermediaries remove `TE` before forwarding the request to the next hop.
- **Reverse-proxy caveat**: Because an intermediary strips every header named in `Connection`, an HTTP/1.1-to-HTTP/2 reverse proxy that blindly strips `TE` without re-synthesizing `TE: trailers` for an HTTP/2 backend (such as gRPC) will break trailer-dependent upstream services.

## 4. HTTP/2 & HTTP/3 `TE: trailers` Restriction (`E228`)

- **Only `TE: trailers` allowed**: Because HTTP/2 and HTTP/3 handle framing natively and forbid HTTP/1.1 transfer-encoding (`Transfer-Encoding` is disallowed), the **only** valid value for `TE` in HTTP/2 and HTTP/3 is `trailers` (widely required by gRPC to carry `grpc-status` and `grpc-message` in trailing `HEADERS` frames). Sending any other `TE` token over HTTP/2 is a protocol error.

## 5. Actionable Engineering Takeaways

1. **Always pair `TE` with `Connection: TE` on HTTP/1.1 hops**: Ensures RFC 9110 compliance and prevents stale hop-by-hop expectations from leaking past proxies.
2. **Explicitly emit `TE: trailers` on HTTP/2 upstream pools serving gRPC**: Do not assume an inbound HTTP/1.1 `TE: trailers` survives `Connection`-option stripping at the proxy layer.
3. **Reject non-`trailers` `TE` values on HTTP/2 and HTTP/3 ingress**: Keeps server framing strict and compliant with RFC 9113/9114.

## 6. References

- [RFC 9110: HTTP Semantics (IETF Datatracker HTML)](https://datatracker.ietf.org/doc/html/rfc9110)
- [HTTP.DEV: `TE` Header Reference](https://http.dev/te)

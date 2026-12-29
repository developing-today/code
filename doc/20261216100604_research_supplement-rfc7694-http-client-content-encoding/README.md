# RFC 7694: HTTP Client-Initiated Content-Encoding (`Accept-Encoding` in Responses)

- **Batch**: `21513-b246` (`code-producer-seat`)
- **Track / Cells**: Track E (`E325`-`E327`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. The Discoverability Gap for Compressed Requests

HTTP allows clients to compress request payloads (for example, `POST` or `PUT` with `Content-Encoding: gzip` or `zstd`), just as servers compress responses. However, prior to **RFC 7694** (J. Reschke, November 2015), `Accept-Encoding` was defined strictly as a **request** header field. Clients had no standard way to discover whether an origin accepted compressed request bodies or whether a `415 Unsupported Media Type` error was caused by an unsupported `Content-Type` versus an unsupported `Content-Encoding`.

RFC 7694 extends `Accept-Encoding` for use as an **HTTP response header field** advertising the content codings a resource was willing to accept in requests at the time of the response.

## 2. Normative Response Semantics

```http
HTTP/1.1 415 Unsupported Media Type
Accept-Encoding: gzip, deflate, zstd
```

1. **Disambiguating `415 Unsupported Media Type`**: When a server rejects a request specifically due to an unsupported request `Content-Encoding`, it SHOULD return `415` **and** include `Accept-Encoding` listing supported request codings. Conversely, when a server returns `415` for an unsupported `Content-Type` (unrelated to content codings), it SHOULD **NOT** include `Accept-Encoding`, avoiding ambiguity for retry logic.
2. **Signaling no compression support (`identity`)**: A response header value containing only `Accept-Encoding: identity` indicates that the resource accepts no content codings on request payloads.
3. **Proactive hinting on `2xx` responses**: Usage is not restricted to `415`. A server may include `Accept-Encoding` on a `2xx` response when a client sends a large uncompressed payload, signaling that future requests to that resource may use compression.
4. **Request-specific scope**: The advertised coding list applies to the specific resource and request context (method, endpoint) at the time of the response and may differ across routes on the same origin.

## 3. Client Retry Pattern

Clients uploading large payloads can either attempt a compressed request directly and fall back to an advertised coding (or uncompressed `identity`) upon receiving `415` + `Accept-Encoding`, or cache the coding list hinted by prior `2xx` responses for that endpoint.

## 4. Sources

- IETF Datatracker (`draft-ietf-httpbis-cice-00` -> RFC 7694): https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-cice-00
- RFC 7694 Info Page: https://www.rfc-editor.org/info/rfc7694/

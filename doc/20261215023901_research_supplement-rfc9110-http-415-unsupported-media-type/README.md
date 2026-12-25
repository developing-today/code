# Research Supplement: RFC 9110 Section 15.5.16 (`415 Unsupported Media Type`)

- **Batch**: `21513-b186` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E244`-`E246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics (STD 97)](https://datatracker.ietf.org/doc/rfc9110/) ([HTML specification](https://datatracker.ietf.org/doc/html/rfc9110)), focusing on Section 15.5.16 (`415 Unsupported Media Type`), which consolidates prior HTTP/1.1 semantics (obsoleting RFC 7231 and RFC 7694) for rejecting unsupported request formats.

## 2. Format Rejection: `Content-Type` vs `Content-Encoding` (`E244`)

- **When to return `415`**: An origin server returns `415 Unsupported Media Type` when it refuses to service a request because the request content is in a format not supported by the target resource for the requested method.
- **Applies to both media types and content codings**: Format mismatches arise either from an unsupported `Content-Type` (for example, `application/xml` sent to a JSON-only endpoint) or an unsupported `Content-Encoding` (for example, `br` or `zstd` compressed request bodies sent to a server that only decodes `gzip` or identity).

## 3. Server Discovery Hints & `415` vs `406` (`E245`)

- **Advertising accepted request encodings**: Following the RFC 7694 semantics folded into RFC 9110, servers rejecting a request due to an unsupported `Content-Encoding` can include an `Accept-Encoding` header field in the `415` response so clients can discover supported request codings without guesswork.
- **Distinguishing `415` from `406` and `400`**:
  - `415 Unsupported Media Type`: The _request_ content's `Content-Type` or `Content-Encoding` is unsupported.
  - `406 Not Acceptable`: The server cannot produce a _response_ matching the client's `Accept*` proactive negotiation headers.
  - `400 Bad Request` / `422 Unprocessable Content`: The media type is supported (for example, `application/json`), but the body syntax or schema semantics are invalid.

## 4. API & Gateway Enforcement Boundaries (`E246`)

- **Strict `Content-Type` checking on state-changing methods**: Rejecting missing or mismatched `Content-Type` headers with `415` before JSON/protobuf parsing prevents parser confusion and blocks unintended cross-origin simple-form submissions to JSON APIs.

## 5. Actionable Engineering Takeaways

1. **Return `415` (not `400`) for wrong `Content-Type` or unsupported `Content-Encoding`**: Keeps client retry logic and API observability cleanly separated from malformed-body errors.
2. **Emit `Accept-Encoding` on `415` responses triggered by compressed request bodies**: Lets SDKs and HTTP clients fall back automatically to a supported compression coding.
3. **Validate media type before body deserialization**: Avoids wasting CPU buffering or parsing payloads in unsupported formats.

## 6. References

- [RFC 9110 (STD 97): HTTP Semantics -- IETF Datatracker Overview](https://datatracker.ietf.org/doc/rfc9110/)
- [RFC 9110: HTTP Semantics -- Section 15.5.16 (`415 Unsupported Media Type`)](https://datatracker.ietf.org/doc/html/rfc9110)

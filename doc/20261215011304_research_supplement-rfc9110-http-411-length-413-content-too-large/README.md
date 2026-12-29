# Research Supplement: RFC 9110 Sections 15.5.12 (`411 Length Required`) & 15.5.14 (`413 Content Too Large`)

- **Batch**: `21513-b183` (`code-producer-seat`)
- **Track / Cells**: Track E (`E241`-`E243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) ([IETF Datatracker summary](https://datatracker.ietf.org/doc/rfc9110/)), specifically Section 15.5.12 (`411 Length Required`) and Section 15.5.14 (`413 Content Too Large`), covering request-framing enforcement and oversized content rejection semantics.

## 2. Section 15.5.12: `411 Length Required` (`E241`)

- **Refusing unframed or indeterminate-length content**: A server sends `411 Length Required` when it refuses to accept a request without a defined `Content-Length` header field (for example, when an endpoint requires known byte length before allocating storage or signing a request body rather than accepting chunked streaming).
- **Client retry path**: The client MAY repeat the request if it adds a valid `Content-Length` header field containing the exact length of the message content.

## 3. Section 15.5.14: `413 Content Too Large` (`E242`)

- **Terminology update from RFC 7231**: RFC 9110 renamed `413` from `Payload Too Large` to `Content Too Large` to align with RFC 9110's unified "content" terminology across HTTP/1.1, HTTP/2, and HTTP/3.
- **Connection closure & `Retry-After`**: When a server refuses to process a request because the request content exceeds what the server is willing or able to process, the server MAY close the connection to prevent the client from continuing to transmit the oversized body. If the condition is temporary, the server SHOULD generate a `Retry-After` header field indicating when the client may try again.

## 4. Proxy, Gateway, & Streaming Interactions (`E243`)

- **Early rejection over HTTP/1.1 vs HTTP/2**: On HTTP/1.1, closing the TCP connection mid-upload can race with the client reading the `413` response unless the client uses `Expect: 100-continue` or drains the socket cleanly; on HTTP/2 and HTTP/3, the server can send the `413` response frame and reset only the offending stream (`RST_STREAM`) without tearing down multiplexed sibling requests.
- **Distinguishing `411`, `413`, and `414`**: Use `411` strictly for missing `Content-Length`, `413` for oversized request body content, and `414 URI Too Long` (Section 15.5.15) for oversized request-target URIs.

## 5. Actionable Engineering Takeaways

1. **Enforce request body size limits at the edge proxy and application layer**: Return `413 Content Too Large` early (ideally before buffering the full upload in memory) and include `Retry-After` only when the limit is transient (such as temporary disk pressure).
2. **Use `Expect: 100-continue` for large HTTP/1.1 uploads**: Allows servers to reject with `411` or `413` before the client transmits megabytes of body data over a connection about to be closed.
3. **Avoid returning `411` on HTTP/2+ endpoints that do not strictly require upfront byte counts**: Prefer streaming bounded readers up to a configured byte cap and returning `413` if exceeded.

## 6. References

- [RFC 9110: HTTP Semantics -- Sections 15.5.12 & 15.5.14](https://datatracker.ietf.org/doc/html/rfc9110)
- [RFC 9110 Document Overview -- IETF Datatracker](https://datatracker.ietf.org/doc/rfc9110/)

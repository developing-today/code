# RFC 6585 Section 5: HTTP `431 Request Header Fields Too Large`

- **Track / Cells**: Track E (`E265`, `E266`, `E267`)
- **Batch**: `21513-b201` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Protocol Semantics and Caching Rule

RFC 6585 Section 5 defines `431 (Request Header Fields Too Large)` for when a server is unwilling to process a request because its header fields exceed acceptable size limits:

- **Two trigger conditions**: Applies both when **a single header field** exceeds a per-field limit (e.g., an overgrown `Authorization` bearer token or long `Referer` URL) and when the **combined set of all request header fields** exceeds the server's total header buffer (e.g., accumulated `X-Forwarded-*` proxy headers, tracing baggage, or repeated custom headers).
- **Actionable diagnostics**: The response representation SHOULD indicate whether a single header or the aggregate header section caused the rejection, and when a single field is responsible, SHOULD identify the offending header name (without echoing sensitive token values in logs or error bodies).
- **Resubmission**: The client MAY resubmit the request after reducing the size of the offending request header fields.
- **Strict non-cacheability**: RFC 6585 explicitly mandates that responses with the `431` status code **MUST NOT be stored by a cache**.

## 2. Operational Distinctions (`431` vs. `413`, `414`, and `400`)

| Status Code                           | Oversized Request Component                                                                                                 | Typical Remediation                                                            |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `431 Request Header Fields Too Large` | Single header field or total header block                                                                                   | Shrink tokens/headers; audit proxy header injection; tune server header buffer |
| `413 Content Too Large`               | Request message payload/body                                                                                                | Reduce upload payload or raise body-size limit                                 |
| `414 URI Too Long`                    | Request target / query string                                                                                               | Move large parameters into a `POST` body                                       |
| `400 Bad Request`                     | General syntax/framing error (note: some proxies like nginx emit `400` when a header exceeds `large_client_header_buffers`) | Inspect proxy/gateway logs before application route handlers                   |

Because reverse proxies and HTTP servers enforce header buffers (for example, Node.js's default 16 KiB `maxHeaderSize` or nginx's `large_client_header_buffers`) **before** dispatching to application code, `431` rejections typically occur at the HTTP parser or gateway layer rather than inside route handlers.

## 3. Primary Sources

- RFC 6585 -- Additional HTTP Status Codes, Section 5 (`431 Request Header Fields Too Large`): https://www.rfc-editor.org/rfc/rfc6585
- MDN Web Docs -- `431 Request Header Fields Too Large`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/431
  | Status Code | Oversized Request Component | Typical Remediation |
  | --- | --- | --- |
  | `431 Request Header Fields Too Large` | Single header field or total header block | Shrink tokens/headers; audit proxy header injection; tune server header buffer |
  | `413 Content Too Large` | Request message payload/body | Reduce upload payload or raise body-size limit |
  | `414 URI Too Long` | Request target / query string | Move large parameters into a `POST` body |
  | `400 Bad Request` | General syntax/framing error (note: some proxies like nginx emit `400` when a header exceeds `large_client_header_buffers`) | Inspect proxy/gateway logs before application route handlers |

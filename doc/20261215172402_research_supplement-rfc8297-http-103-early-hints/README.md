# RFC 8297: An HTTP Status Code for Indicating Hints (`103 Early Hints`)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b215` / Track E (`E283`-`E285`)
- **Primary Reference**: K. Oku, _An HTTP Status Code for Indicating Hints_, IETF RFC 8297, Experimental, December 2017 (`https://www.rfc-editor.org/info/rfc8297/`).

## 1. Motivation and Status Semantics

Origin servers frequently cannot emit the final HTTP response header block immediately (for example, while awaiting upstream RPCs or database queries to determine the final status code), yet already know critical subresources (such as stylesheets or scripts) referenced via `Link: <...>; rel=preload`.

- **`103 Early Hints` Informational Response**: Defined as an HTTP `1xx` informational status code (per RFC 7231 Section 6.2 / RFC 9110) indicating that the server is **likely** to include the carried header fields in the subsequent final response.
- **Comparison with HTTP/2 Server Push**: Unlike HTTP/2 Server Push (RFC 7540), which is restricted to same-origin resources and risks wasting bandwidth pushing assets already cached by the client or intermediaries, `103 Early Hints` sends only lightweight `Link` hints (including cross-origin URLs) so the client or caching intermediary decides what to fetch.

## 2. Protocol Behavior and Operational Constraints

1. **Speculative / Non-Binding Nature**: Header fields sent in a `103` response are hints only; the final response (e.g., `200 OK`, `302 Found`, or `4xx`/`5xx`) MAY omit, modify, or supersede them. Clients MUST still process the final response authoritatively.
2. **Multiple `103` Responses**: A server MAY transmit more than one `103` informational response before the final response if additional hints become available during backend processing.
3. **Intermediary Forwarding**: Proxies and CDNs MAY forward `103` responses downstream or consume them to warm caches / initiate upstream fetches, while remaining cautious with legacy HTTP/1.1 clients that mishandle unexpected `1xx` informational responses.

## 3. Spec-Gen and Verification Implications

- HTTP gateway and client specs supporting `103 Early Hints` should verify multi-`1xx` framing before the final status line, ensure `103` headers never overwrite final-response security or caching semantics, and test graceful degradation when the final response is a redirect or error.
- **Primary Reference**: K. Oku, _An HTTP Status Code for Indicating Hints_, IETF RFC 8297, Experimental, December 2017 (`https://www.rfc-editor.org/info/rfc8297/`).

# RFC 9110: HTTP 501 Not Implemented and 505 HTTP Version Not Supported

- **Track / Cells**: Track E (`E259`, `E260`, `E261`)
- **Batch**: `21513-b197` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. `501 Not Implemented` (RFC 9110 Section 15.6.2)

`501 Not Implemented` indicates that the server **does not support the functionality required to fulfill the request** -- most commonly when the server does not recognize the request method and cannot support it for any resource:

- **Heuristically cacheable by default**: Unlike `500`, `502`, `503`, `504`, and `505`, a `501` response **is cacheable by default** (unless explicit cache-control directives or method semantics prohibit caching), because missing server capability is structural rather than transient.
- **Boundary with `405 Method Not Allowed`**: Use `405` (with an `Allow` header) when the server _recognizes_ the request method globally but forbids it on the _target resource_; use `501` when the server does not implement the method at all.

## 2. `505 HTTP Version Not Supported` (RFC 9110 Section 15.6.6)

`505 HTTP Version Not Supported` indicates that the server **does not support, or refuses to support, the major version of HTTP** that was used in the request message:

- **Major vs. minor version**: `505` applies to unsupported _major_ protocol versions (for example, an origin rejecting an unsupported major version token in the request line), whereas servers generally handle higher minor versions within a supported major version gracefully.
- **Diagnostic representation**: Servers returning `505` should include a response representation explaining why the version is unsupported and which protocol versions the server supports.
- **Non-cacheable by default**: `505` is not heuristically cacheable.

## 3. Primary Sources

- RFC 9110 -- HTTP Semantics (Sections 15.6.2 and 15.6.6): https://datatracker.ietf.org/doc/rfc9110/

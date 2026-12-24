# RFC 7617: The 'Basic' HTTP Authentication Scheme

- **Batch**: `21513-b293` (`Track B`, cells `B388`-`B390`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://www.rfc-editor.org/info/rfc7617/ (RFC 7617, J. Reschke, September 2015; obsoletes Basic auth in RFC 2617)
  - https://datatracker.ietf.org/doc/draft-ietf-httpauth-basicauth-update/07/

## 1. Protocol Flow and Wire Encoding

RFC 7617 extracts and updates the HTTP `Basic` authentication scheme (originally specified in RFC 2617) and registers it with IANA:

1. **Server Challenge (`WWW-Authenticate`)**: A server protecting a resource responds with HTTP `401 Unauthorized` (or `407 Proxy Authentication Required` with `Proxy-Authenticate`) carrying `Basic realm="<protection-space>"`, optionally accompanied by `charset="UTF-8"`.
2. **Client Response (`Authorization`)**: The client concatenates `user-id`, a single colon (`:`), and `password` (`user-id ":" password`), encodes the resulting octet sequence using standard Base64 (RFC 4648 Section 4), and sends `Authorization: Basic <base64-value>`.
3. **Colon Restriction**: Because the first colon separates `user-id` from `password`, a `user-id` containing a `:` character is **invalid**; colons appearing after the first `:` belong to the password.

## 2. The Advisory `charset="UTF-8"` Parameter (Section 2.1)

RFC 2617 left character encoding of non-ASCII user-ids and passwords unspecified, causing interoperability failures across browsers and servers. RFC 7617 introduces the optional, advisory `charset` challenge parameter:

- **Only Allowed Value**: `"UTF-8"` (case-insensitive matching for the parameter value per HTTP auth syntax).
- **Backward Compatibility**: User agents that already default to UTF-8 implement `charset="UTF-8"` automatically; legacy user agents that do not recognize `charset` ignore the parameter and keep their existing default behavior.
- **Normalization and Case Sensitivity**: RFC 7617 removes RFC 2617's misleading claim about case-sensitivity differences between user-ids and passwords and aligns character handling with PRECIS / SASLprep guidance.

## 3. Security Considerations and Deployment Guardrails

- **No Confidentiality Without TLS**: Base64 is an encoding, not encryption. `Basic` authentication transmits the raw `user-id:password` pair on every request and MUST only be used over an encrypted transport (HTTPS/TLS) in production.
- **Realm Hygiene**: Use descriptive, host-scoped `realm` strings so users and clients understand which protection space is requesting authentication.
- **Log Redaction**: Proxies, gateways, and servers MUST redact `Authorization` and `Proxy-Authorization` headers from access logs, error traces, and telemetry pipelines so plaintext passwords are never persisted.

# Research Supplement: RFC 9112 HTTP/1.1 Message Framing & Request Smuggling Defenses

- **Batch**: `21513-b88` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C115`-`C117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement distills the normative HTTP/1.1 message body framing rules in [RFC 9112: HTTP/1.1](https://www.rfc-editor.org/rfc/rfc9112.txt) (Section 6.3 and Section 11.2). It focuses on `Transfer-Encoding` vs `Content-Length` precedence, mandatory rejection and connection-close rules for ambiguous messages, and proxy/origin desynchronization (CL.TE, TE.CL, and TE.TE) defenses.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Message Body Length Precedence (RFC 9112 Section 6.3)

HTTP/1.1 receivers determine message body length strictly in the following precedence order:

1. **No-Body Responses**: Responses to `HEAD` requests, `1xx` (Informational), `204` (No Content), `304` (Not Modified), and `2xx` responses to `CONNECT` cannot contain a message body regardless of header fields.
2. **`Transfer-Encoding` Overrides `Content-Length`**:
   - A sender MUST NOT send a `Content-Length` header field in any message that contains a `Transfer-Encoding` header field.
   - If a message arrives with **both** `Transfer-Encoding` and `Content-Length`, `Transfer-Encoding` overrides `Content-Length`, **AND** the message ought to be treated as an error (specifically, a server MAY reject it with `400 Bad Request` and MUST close the connection to prevent framing desynchronization).
   - If an intermediary chooses to forward such a message rather than rejecting it, it MUST remove the received `Content-Length` before forwarding.
3. **Final Coding Must Be `chunked` on Requests**:
   - If `Transfer-Encoding` is present in a **request** and `chunked` is **not** the final transfer coding, the server MUST respond with `400 Bad Request` and close the connection (because requests cannot be delimited by closing the connection).
4. **Multiple / Conflicting `Content-Length` Values**:
   - If a message contains multiple `Content-Length` header fields (or a comma-separated list) with differing values, or an invalid non-digit value, the message MUST be rejected as invalid (`400 Bad Request`) and the connection closed.
5. **Valid `Content-Length`**: Defines the exact message body length in octets.
6. **Neither Header Present**:
   - For a **request**, the body length is `0` octets (requests are never delimited by EOF/connection close).
   - For a **response**, the body is delimited by the server closing the connection.

### 2.2 Request Smuggling Desynchronization Classes (RFC 9112 Section 11.2)

Request smuggling arises whenever a frontend proxy/load balancer and a backend origin disagree on where one pipelined or keep-alive HTTP/1.1 request ends and the next begins:

- **CL.TE**: Frontend frames using `Content-Length`; backend frames using `Transfer-Encoding: chunked`, leaving trailing bytes in the shared upstream keep-alive buffer to prefix the next user's request.
- **TE.CL**: Frontend frames using `Transfer-Encoding: chunked`; backend frames using `Content-Length`, leaving the remainder of the chunked body queued as a smuggled second request.
- **TE.TE (Obfuscated `Transfer-Encoding`)**: Both hops support `Transfer-Encoding`, but one ignores a malformed/obfuscated variant (e.g., whitespace before `:`, duplicate `Transfer-Encoding` headers, unknown coding names, or obs-fold continuation lines) and falls back to `Content-Length`.

## 3. Hardening Checklist for HTTP/1.1 Parsers & Reverse Proxies

| Control                                                                                                                           | Normative Basis            | Effect                                                                  |
| --------------------------------------------------------------------------------------------------------------------------------- | -------------------------- | ----------------------------------------------------------------------- |
| Reject any request containing both `Transfer-Encoding` and `Content-Length` with `400` + `Connection: close`                      | RFC 9112 Section 6.3       | Eliminates CL.TE and TE.CL ambiguity at the edge                        |
| Reject whitespace between header field-name and colon (`Transfer-Encoding : chunked`) and obs-fold (`                             |
| `)                                                                                                                                | RFC 9112 Section 5.1 / 5.2 | Eliminates TE.TE header-name obfuscation                                |
| Reject duplicate `Content-Length` headers even if values match, or strictly normalize to a single canonical header                | RFC 9112 Section 6.3       | Prevents parser divergence on comma-joined vs repeated headers          |
| Require strict CRLF (`\r\n`) line endings; reject bare LF (`\n`) or bare CR (`\r`) in request-line, headers, and chunk-size lines | RFC 9112 Section 2.2 / 7.1 | Prevents line-ending desynchronization across proxies                   |
| Prefer HTTP/2 end-to-end (frontend-to-backend) where frame lengths are explicit binary fields                                     | RFC 9113                   | Removes text-based framing ambiguity when HTTP/1.1 downgrade is avoided |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9112: HTTP/1.1 (Message Syntax and Routing)](https://www.rfc-editor.org/rfc/rfc9112.txt)
  | Control | Normative Basis | Effect |
  | --- | --- | --- |
  | Reject any request containing both `Transfer-Encoding` and `Content-Length` with `400` + `Connection: close` | RFC 9112 Section 6.3 | Eliminates CL.TE and TE.CL ambiguity at the edge |
  | Reject whitespace between header field-name and colon (`Transfer-Encoding : chunked`) and obs-fold (`
 `) | RFC 9112 Section 5.1 / 5.2 | Eliminates TE.TE header-name obfuscation |
  | Reject duplicate `Content-Length` headers even if values match, or strictly normalize to a single canonical header | RFC 9112 Section 6.3 | Prevents parser divergence on comma-joined vs repeated headers |
  | Require strict CRLF (`
`) line endings; reject bare LF (`
`) or bare CR (`
`) in request-line, headers, and chunk-size lines | RFC 9112 Section 2.2 / 7.1 | Prevents line-ending desynchronization across proxies |
  | Prefer HTTP/2 end-to-end (frontend-to-backend) where frame lengths are explicit binary fields | RFC 9113 | Removes text-based framing ambiguity when HTTP/1.1 downgrade is avoided |

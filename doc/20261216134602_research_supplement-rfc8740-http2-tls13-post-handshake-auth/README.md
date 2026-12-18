# RFC 8740: Using TLS 1.3 with HTTP/2

- **Batch**: `21513-b253` (`Track E`, cells `E334`-`E336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - D. Benjamin, "Using TLS 1.3 with HTTP/2", RFC 8740 (Standards Track, February 2020; updates RFC 7540, folded into RFC 9113): https://www.rfc-editor.org/info/rfc8740/
  - Draft reference (`draft-ietf-httpbis-http2-tls13-00`): https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-http2-tls13-00

## 1. Background: Why TLS 1.3 Created an Ambiguity for HTTP/2

In HTTP/1.1 over TLS 1.2, servers occasionally triggered mid-connection TLS renegotiation to request a client certificate reactively for a specific URL path. Because HTTP/2 (RFC 7540) multiplexes many concurrent requests on one connection, a client cannot correlate a mid-connection certificate request with the specific HTTP stream that triggered it; accordingly, RFC 7540 Section 9.2.1 prohibited TLS 1.2 renegotiation.

TLS 1.3 (RFC 8446) removed renegotiation and replaced it with two separate mechanisms:

1. **Post-handshake authentication** (`CertificateRequest` after the initial handshake), and
2. **Key updates** (`KeyUpdate` for refreshing traffic keys).

RFC 8740 resolved the ambiguity over how RFC 7540's prohibition applied to TLS 1.3, and its rules were later incorporated directly into RFC 9113 (HTTP/2).

## 2. Normative Rules for HTTP/2 Over TLS 1.3

| Mechanism                               | Rule Under RFC 8740 / RFC 9113                                                                                                                                           | Client / Server Behavior                                                                                                                                                |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Post-handshake `CertificateRequest`** | **MUST NOT** be sent by HTTP/2 servers (not even before the HTTP/2 connection preface, since TLS 1.3 already encrypts client certificates during the initial handshake). | HTTP/2 clients **MUST** treat any post-handshake TLS 1.3 `CertificateRequest` as a connection error of type `PROTOCOL_ERROR`.                                           |
| **`post_handshake_auth` TLS extension** | Clients offering both `h2` and `http/1.1` in ALPN **MAY** still advertise `post_handshake_auth` in `ClientHello` for HTTP/1.1 fallback.                                  | Advertising `post_handshake_auth` does **not** permit post-handshake auth when `h2` is selected via ALPN; servers must still refrain from sending `CertificateRequest`. |
| **TLS 1.3 `KeyUpdate`**                 | **Permitted and required** -- RFC 7540 Section 9.2.1 does not restrict key updates.                                                                                      | HTTP/2 implementations **MUST** support TLS 1.3 `KeyUpdate` so long-lived HTTP/2 connections can refresh symmetric traffic keys safely.                                 |

## 3. Operational Takeaways for mTLS & Reverse Proxies

- **Initial handshake or `HTTP_1_1_REQUIRED` fallback**: If a server needs per-path reactive client certificates, it cannot request them post-handshake on an `h2` connection; it must either request client auth during the initial TLS 1.3 handshake (using a dedicated hostname/SNI) or respond with `HTTP_1_1_REQUIRED` so the client retries over HTTP/1.1.
- **Long-lived connections & certificate rotation**: Because client identity is bound at the initial handshake and post-handshake re-authentication is banned in HTTP/2, operators should bound maximum connection age (for example, gRPC `max_connection_age`) to force periodic re-handshakes for certificate rotation.

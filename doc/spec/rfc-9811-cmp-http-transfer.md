# RFC 9811: Internet X.509 Public Key Infrastructure -- HTTP Transfer for the Certificate Management Protocol (CMP)

## 1. Document Metadata

- **Identifier:** RFC 9811
- **Title:** Internet X.509 Public Key Infrastructure -- HTTP Transfer for the Certificate Management Protocol (CMP)
- **Status:** Proposed Standard (July 2025)
- **Authors:** H. Brockhaus, D. von Oheimb, M. Ounsworth, J. Gray
- **Working Group / Area:** IETF LAMPS, Security (SEC) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9811/
- **Obsoletes:** RFC 6712 (and, together with RFC 9810, obsoletes RFC 9480)

## 2. Purpose and HTTP Layering

RFC 9811 specifies how to layer Certificate Management Protocol (CMP, RFC 9810) messages over HTTP (RFC 9110 and RFC 9112). In accordance with BCP 56 (RFC 9205), it drops the legacy HTTP/1.0 support requirement from RFC 6712 and aligns CMP transport with modern HTTP semantics and well-known URI conventions.

## 3. Request Framing and Media Types

- **Method:** Every CMP request carrying a DER-encoded `PKIMessage` MUST be sent as the body of an HTTP `POST` request.
- **Content-Type:** Requests and responses carrying a `PKIMessage` MUST use `Content-Type: application/pkixcmp`.
- **Legacy interoperability:** Servers MAY accept and handle the legacy `application/pkixcmp-poll` media type identically to `application/pkixcmp`.

## 4. Well-Known Request-URI Structure

CMP HTTP servers MUST support the well-known URI prefix `/.well-known/cmp` (RFC 8615), with optional profile and operation path segments aligned with RFC 9483:

- `/.well-known/cmp`
- `/.well-known/cmp/<operation>`
- `/.well-known/cmp/p/<name>`
- `/.well-known/cmp/p/<name>/<operation>`

Where `p/<name>` identifies a certificate profile or CA/RA endpoint label and `<operation>` identifies the CMP operation path segment.

## 5. HTTP Status Code Semantics

### 5.1 Standard Request-Response Transactions

- **200 OK:** A successful CMP response carrying a `PKIMessage` MUST return HTTP `200 OK`. Other `2xx` status codes MUST NOT be used for normal CMP responses.
- **Error forwarding and client handling:** Clients MUST support handling a CMP response `PKIMessage` carried inside `2xx`, `4xx`, or `5xx` HTTP responses. Intermediaries and servers MUST forward CMP messages even when an HTTP error status code is present so CMP-level `PKIStatusInfo` error diagnostics reach the client.

### 5.2 Pushed CA Announcements

When a CA or RA pushes unsolicited CMP announcements via HTTP `POST` -- specifically CA Key Update (`[15]`), Certificate (`[16]`), Revocation (`[17]`), or CRL (`[18]`) announcements -- the receiver responds with an empty HTTP body and one of:

| HTTP Status    | Meaning                                                                      |
| :------------- | :--------------------------------------------------------------------------- |
| `201 Created`  | The pushed announcement was stored or is already present.                    |
| `202 Accepted` | The pushed announcement was accepted and queued for asynchronous processing. |
| `4xx` / `5xx`  | The receiver rejected or failed to process the pushed announcement.          |

## 6. Security Considerations

- **Idle connection management:** Servers should terminate idle HTTP connections to mitigate denial-of-service (DoS) resource exhaustion.
- **Transaction state isolation:** Implementations MUST NOT alter CMP transaction state based solely on HTTP-layer metadata or transport status codes; cryptographic CMP message validation governs protocol state.
- **Redirect attack surface:** Handling `301 Moved Permanently` redirects over unprotected HTTP exposes clients to man-in-the-middle (MITM) permanent DoS by caching a malicious redirect target.
- **Transport protection:** Use HTTPS (TLS) or IPsec to protect message confidentiality/privacy and to support initial RA/CA authentication before CMP credentials are established.

## 7. IANA Considerations

RFC 9811 updates the authoritative specification reference to RFC 9811 in the following IANA registries:

- `Media Types`: `application/pkixcmp`
- `CoAP Content-Formats`: `application/pkixcmp`
- `Well-Known URIs`: `cmp`
- `CMP Well-Known URI Path Segments`: `p`

# RFC 10003: Certificate Management over CMS (CMC): Transport Protocols

## Metadata

- **RFC:** 10003
- **Title:** Certificate Management over CMS (CMC): Transport Protocols
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** LAMPS WG / Security Area (SEC)
- **Published:** July 2026
- **DOI:** 10.17487/RFC10003
- **Editors:** J. Mandel (AKAYLA), S. Turner (sn3rd)
- **Relations:** Obsoletes RFC 5273 and RFC 6402; companion to RFC 10002 (CMC) and RFC 10004 (Compliance); incorporates Erratum 3593
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10003/

## 1. Scope and Purpose

RFC 10003 defines four interoperable transport bindings for carrying RFC 10002 CMC enrollment requests and responses: File-Based, Mail-Based (MIME/SMTP), HTTP-Based (primary), and TCP-Based. It replaces RFC 5273 and the transport sections of RFC 6402, modernizes TLS requirements to BCP 195, and prohibits TLS 1.3 / QUIC 0-RTT early data on non-idempotent enrollment requests.

## 2. Transport Bindings (Sections 4-7)

### 2.1 File-Based Transport (Section 4)

- Binary BER/DER encoded, strictly **one** CMC request or response per file.
- Recommended filename extensions (SHOULD):
  - `.p10` -- Simple PKI Request
  - `.crq` -- Full PKI Request
  - `.p7c` -- Simple PKI Response
  - `.crp` -- Full PKI Response

### 2.2 Mail-Based Transport (Section 5, Table 2)

- Uses MIME wrapping (wrapping between nested CMS layers is optional).
- Non-ASCII characters are prohibited in `name` and `filename` MIME parameters.

| CMC Message Type    | MIME `Content-Type`                               | Extension |
| ------------------- | ------------------------------------------------- | --------- |
| Simple PKI Request  | `application/pkcs10`                              | `.p10`    |
| Simple PKI Response | `application/pkcs7-mime; smime-type=certs-only`   | `.p7c`    |
| Full PKI Request    | `application/pkcs7-mime; smime-type=CMC-Request`  | `.p7m`    |
| Full PKI Response   | `application/pkcs7-mime; smime-type=CMC-Response` | `.p7m`    |

### 2.3 HTTP-Based Transport (Section 6 -- Primary)

- **Method and Body:** Clients send HTTP `POST` requests carrying the raw binary BER/DER CMC payload with the matching Table 2 `Content-Type` header.
- **Success Codes:** Servers return `2XX` HTTP status codes for successfully transported CMC responses (CMC-level errors are conveyed inside `statusInfo`/`statusInfoV2`).
- **TLS Requirements:** HTTPS deployments MUST comply with BCP 195 (TLS 1.2 or higher, replacing legacy TLS 1.0 guidance).
- **0-RTT Prohibition:** TLS 1.3 and QUIC deployments **MUST NOT use 0-RTT early data** for CMC HTTP `POST` requests because enrollment and revocation operations are non-idempotent and vulnerable to replay.
- **Stateless Transport:** Servers MUST NOT rely on HTTP authentication headers or HTTP Cookies to authenticate CMC requests; authentication belongs at the CMC/CMS layer.

### 2.4 TCP-Based Transport (Section 7)

- Carries raw binary CMS messages directly over TCP with no additional framing header beyond ASN.1 length encoding.
- **IANA Port:** Service name `pkix-cmc` on **TCP port 5318**.
- **Connection Reuse and Pipelining:** Reusing an open TCP connection across sequential transactions is RECOMMENDED, but **TCP pipelining is restricted**: a client MUST wait for the complete response to the current request before transmitting the next request on the same connection.

## 3. IANA Considerations (Section 8)

- Registers service name `pkix-cmc` on TCP port `5318` in the Service Name and Transport Protocol Port Number Registry.
- Updates `smime-type` parameter registry references for `CMC-Request` and `CMC-Response` to point to RFC 10003.

## 4. Security Considerations (Section 9)

- **Replay Defense:** Clients and servers SHOULD use CMC `senderNonce` and `recipientNonce` controls alongside TLS (without 0-RTT) to prevent request replay.
- **Message-Layer Confidentiality:** When no out-of-band trust exists or when messages traverse multi-hop SMTP relays (noting `REQUIRETLS`, RFC 8689, cannot guarantee end-to-end hop encryption everywhere), deployments SHOULD shroud CMC payloads inside CMS `EnvelopedData` or `AuthEnvelopedData`.
- **Filesystem Controls:** File-based transport staging directories MUST enforce strict OS filesystem permissions to prevent tampering or unauthorized disclosure of private enrollment metadata.

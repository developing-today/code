# RFC 9729: The Concealed HTTP Authentication Scheme

## Document Metadata

| Field                | Value                                                                       |
| -------------------- | --------------------------------------------------------------------------- |
| RFC Number           | RFC 9729                                                                    |
| Title                | The Concealed HTTP Authentication Scheme                                    |
| Category             | Standards Track (Proposed Standard)                                         |
| Published            | February 2025                                                               |
| Authors              | D. Schinazi (Google), D. Oliver (Guardian Project), J. Hoyland (Cloudflare) |
| Working Group / Area | HTTP (HTTPBIS) / Web and Internet Transport (WIT)                           |
| Stream               | IETF                                                                        |
| DOI                  | 10.17487/RFC9729                                                            |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9729/                                    |

## 1. Overview and Scope

RFC 9729 defines the `Concealed` HTTP authentication scheme, a non-probeable, asymmetric cryptographic authentication scheme for HTTP over TLS (HTTP/1.1 over TLS, HTTP/2, and HTTP/3 over QUIC-TLS). Originally designed as part of early MASQUE work, it allows an origin server to grant access to protected services or capabilities exclusively to clients that already possess a pre-distributed key pair and key ID, without revealing to unauthenticated probers that authentication is supported or required.

Conventional signature-based HTTP authentication schemes (such as HOBA, RFC 7486) require the origin to return a `401 Unauthorized` challenge carrying a fresh server nonce, making the protected resource probeable. RFC 9729 eliminates server-sent challenges by deriving fresh, session-bound signing input from a **TLS keying material exporter** (RFC 8446 Section 7.5 for TLS 1.3; RFC 5705 for TLS 1.2).

## 2. TLS Keying Material Exporter Construction

### 2.1 Exporter Parameters

When authenticating a request, the client computes a 48-byte exporter output using:

- **Exporter label**: `"EXPORTER-HTTP-Concealed-Authentication"` (IANA registered: `DTLS-OK: N`, `Recommended: Y`).
- **Exporter output length**: **48 bytes**.
- **Exporter context**: Binary structure encoded with QUIC variable-length integers (RFC 9000 Section 16, minimal encoding) and 16-bit big-endian unsigned integers:

```
Signature Algorithm (16),
Key ID Length (i),      Key ID (..),
Public Key Length (i),  Public Key (..),
Scheme Length (i),      Scheme (..),
Host Length (i),        Host (..),
Port (16),
Realm Length (i),       Realm (..)
```

- `Port` is network byte order (explicit port or default port for the URI scheme per RFC 3986).
- `Realm` is empty (0-length) if the `realm` authentication parameter is absent; RFC 9729 defines no origin-to-client realm discovery mechanism.

### 2.2 Public Key Encodings

Both the context `Public Key` field and the `a` authentication parameter carry the exact same encoding, determined by `SignatureScheme`:

- **RSASSA-PSS**: `RSAPublicKey` (RFC 8017 / PKCS #1) encoded strictly in **DER** (ITU-T X.690); non-DER BER encodings MUST be rejected.
- **ECDSA**: `UncompressedPointRepresentation` (RFC 8446 Section 4.2.8.2) for the curve of the chosen `SignatureScheme`.
- **EdDSA**: Raw byte string encoding per RFC 8032.

### 2.3 Exporter Output Split and Signature Computation

The 48-byte exporter output is partitioned into two fixed fields:

- **Signature Input** (first 32 bytes / 256 bits): Signed by the client's private key.
- **Verification** (next 16 bytes / 128 bits): Sent in the `v` parameter so the server verifies exporter agreement and mitigates multi-input signature ambiguity.

Following the TLS 1.3 `CertificateVerify` domain-separation pattern (RFC 8446 Section 4.4.3), the client signs the concatenation of:

1. 64 octets of ASCII space (`0x20` repeated 64 times),
2. The ASCII context string `"HTTP Concealed Authentication"`,
3. A single `0x00` separator octet, and
4. The 32-byte `Signature Input`.

## 3. HTTP Authentication Parameters (`Authorization` / `Proxy-Authorization`)

All five parameters are **REQUIRED** under the `Concealed` scheme. Byte sequences use **base64url without quotes and without padding** (`*( ALPHA / DIGIT / "-" / "_" )`); integers use base-10 digits without leading zeroes except `"0"` (`%x31-39 1*4( DIGIT ) / "0"`).

| Parameter | Encoding                | Purpose                                                                    |
| --------- | ----------------------- | -------------------------------------------------------------------------- |
| `k`       | base64url byte sequence | Key ID pointing to the backend's authorized public-key database entry      |
| `a`       | base64url byte sequence | Client public key (prevents key-confusion attacks)                         |
| `s`       | integer (`0`..`65535`)  | IANA TLS `SignatureScheme` code point (e.g., `2055` for Ed25519)           |
| `v`       | base64url byte sequence | 16-byte `Verification` value from the TLS exporter output                  |
| `p`       | base64url byte sequence | Cryptographic signature (proof) computed over the prefixed Signature Input |

## 4. Split Frontend / Backend Server Architecture

RFC 9729 explicitly supports both monolithic origins and split deployments where a TLS-terminating **frontend** (HTTP gateway) forwards requests to an authenticated **backend** (origin server holding the key database):

1. **Frontend handling**: Parses `Authorization` / `Proxy-Authorization` when scheme is `Concealed`. If any required parameter is missing or malformed, the frontend MUST ignore the entire header. Otherwise, it computes the 48-byte TLS key exporter output and attaches it via the `Concealed-Auth-Export` request header.
2. **`Concealed-Auth-Export` header**: Structured Field Byte Sequence Item (RFC 9651 Section 3.3.5, standard non-URL-safe base64 delimited by `:...:`) carrying the 48-byte exporter output with no parameters. Frontends MUST strip any client-supplied `Concealed-Auth-Export` header; backends MUST ignore `Concealed-Auth-Export` unless received from a trusted frontend.
3. **Backend verification (5 checks)**:
   - Parse and validate all five required parameters (`k`, `a`, `s`, `v`, `p`).
   - Look up `k` in the authorized key database.
   - Verify the stored public key equals `a`.
   - Verify `v` matches bytes `32..48` of the exporter output.
   - Verify signature `p` over the domain-separated 32-byte `Signature Input`.
   - If **any** check fails, the backend MUST treat the request as if the `Authorization` / `Proxy-Authorization` header were absent.

## 5. Non-Probeable Server Behavior and TLS Requirements

- **Indistinguishable failure responses**: Non-probeable servers MUST return the exact same response (e.g., `404 Not Found`, never `401 Unauthorized`) for failed or absent authentication as for nonexistent resources, avoid unauthenticated discovery links, and carefully manage verification timing side channels.
- **Mandatory TLS session binding**: Clients MUST NOT use `Concealed` unless either:
  1. TLS version is **1.3 or higher** (RFC 8446), or
  2. TLS version is **1.2** with the **Extended Master Secret** extension negotiated (RFC 7627).
     Servers receiving `Concealed` on non-compliant connections MUST treat authentication as absent.
- **Freshness and multiplexing**: Proofs are bound to the TLS connection rather than individual HTTP requests (improving HPACK/QPACK compression). Servers needing tighter freshness can trigger connection rotation (e.g., HTTP/3 `GOAWAY`). Clients multiplexing distinct security contexts on one connection MUST isolate header visibility.
- **Key hygiene**: Asymmetric keys used for `Concealed` MUST NOT be reused in other protocols; origin-specific keys prevent cross-origin request linkability.

## 6. IANA Registrations

| Registry                    | Registered Entry                         | Details                                      |
| --------------------------- | ---------------------------------------- | -------------------------------------------- |
| HTTP Authentication Schemes | `Concealed`                              | Reference: RFC 9729                          |
| TLS Exporter Labels         | `EXPORTER-HTTP-Concealed-Authentication` | `DTLS-OK: N`, `Recommended: Y`               |
| HTTP Field Name Registry    | `Concealed-Auth-Export`                  | Status: `permanent`, Structured Type: `Item` |

## 7. Implementation Guidance

- Reject non-DER BER RSA public keys and non-minimal QUIC varint lengths in the exporter context.
- Always strip inbound client `Concealed-Auth-Export` headers at the TLS-terminating edge before forwarding to upstream backends.
- Enforce TLS 1.3+ or TLS 1.2 + EMS (RFC 7627) at both client and server before invoking the exporter.

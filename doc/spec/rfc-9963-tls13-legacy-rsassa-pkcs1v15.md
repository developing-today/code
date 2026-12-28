# RFC 9963: Legacy RSASSA-PKCS1-v1_5 Code Points for TLS 1.3

- **Document:** [RFC 9963](https://www.rfc-editor.org/info/rfc9963/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Area / Working Group:** Security Area (SEC) / Transport Layer Security (TLS)
- **Published:** April 2026
- **Authors:** D. Benjamin (Google LLC), A. Popov (Microsoft Corp.)
- **DOI:** `10.17487/RFC9963`

## 1. Purpose and Scope

TLS 1.3 (RFC 8446) removed RSASSA-PKCS1-v1_5 from handshake `CertificateVerify` signatures in favor of RSASSA-PSS with salt length equal to digest length. However, legacy client hardware security devices (such as TPM 1.2 or non-FIPS-186-4 TPM 2.0 modules) hold client private keys that cannot produce TLS 1.3-compliant RSASSA-PSS signatures. Without a controlled escape hatch, deployments are forced to downgrade to TLS 1.2, exposing client certificates in plaintext and preventing adoption of post-quantum hybrid key exchange (e.g., RFC 9954).

RFC 9963 registers three legacy RSASSA-PKCS1-v1_5 `SignatureScheme` code points restricted strictly to TLS 1.3 client authentication (`CertificateVerify`).

## 2. IANA TLS SignatureScheme Registrations

RFC 9963 assigns the following values in the IANA `TLS SignatureScheme` registry, all marked `Recommended = N`:

| Value    | Description               | Hash Algorithm | Recommended |
| -------- | ------------------------- | -------------- | ----------- |
| `0x0420` | `rsa_pkcs1_sha256_legacy` | SHA-256        | `N`         |
| `0x0520` | `rsa_pkcs1_sha384_legacy` | SHA-384        | `N`         |
| `0x0620` | `rsa_pkcs1_sha512_legacy` | SHA-512        | `N`         |

## 3. Normative Client-Only Protocol Rules (Section 3)

These code points are defined ONLY for TLS 1.3 client `CertificateVerify` messages. They MUST NOT be used in X.509 certificates or in server `CertificateVerify` messages.

- **Client restrictions:**
  - Clients MUST NOT advertise `0x0420`, `0x0520`, or `0x0620` in `ClientHello.signature_algorithms`.
  - Clients MUST NOT accept these code points in a server `CertificateVerify` message (abort the handshake if received).
  - Clients SHOULD NOT use these code points when the client private key supports RSASSA-PSS.
- **Server rules:**
  - Servers MAY offer these code points in `CertificateRequest.signature_algorithms` and accept them in client `CertificateVerify`.
  - Servers MUST NOT accept these code points in client `CertificateVerify` unless the server explicitly offered the corresponding code point in `CertificateRequest`.
- **Default-off deployment policy:** TLS implementations SHOULD disable these code points by default, requiring explicit opt-in configuration where legacy client hardware requires them.

## 4. Strict DER and DigestInfo Security Mandate (Section 4)

To prevent Bleichenbacher-style and NSS-style RSASSA-PKCS1-v1_5 signature forgery attacks (such as MFSA 2014-73):

- Implementations MUST strictly follow RFC 8017 Section 8.2 (`RSASSA-PKCS1-V1_5-SIGN` / `RSASSA-PKCS1-V1_5-VERIFY`).
- Clients MUST include the mandatory ASN.1 `NULL` parameter in `DigestInfo.digestAlgorithm.parameters` and emit strictly valid DER (ITU-T X.690).
- Servers MUST perform strict DER / `DigestInfo` validation (comparing against the exact expected DER-encoded `DigestInfo` prefix or verifying strict RFC 8017 encoding) and MUST reject any signature violating this encoding.

## 5. Implementation Checklist

1. Register `0x0420` (`rsa_pkcs1_sha256_legacy`), `0x0520` (`rsa_pkcs1_sha384_legacy`), and `0x0620` (`rsa_pkcs1_sha512_legacy`) with default-disabled feature flags.
2. Enforce strict directionality: forbid client advertisement in `ClientHello.signature_algorithms`, forbid acceptance in server `CertificateVerify`, and forbid certificate signature use.
3. Require server `CertificateVerify` verification to reject any legacy code point not previously offered in `CertificateRequest.signature_algorithms`.
4. Enforce strict RFC 8017 Section 8.2 / X.690 DER `DigestInfo` encoding with mandatory ASN.1 `NULL` parameter; reject any lenient or non-canonical padding/BER encodings.
5. Prefer RSASSA-PSS whenever the client key supports it.

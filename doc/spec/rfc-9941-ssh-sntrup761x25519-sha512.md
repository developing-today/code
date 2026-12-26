# RFC 9941: Secure Shell (SSH) Key Exchange Method Using Hybrid Streamlined NTRU Prime sntrup761 and X25519 with SHA-512: sntrup761x25519-sha512

- **RFC:** [RFC 9941](https://www.rfc-editor.org/info/rfc9941/)
- **Title:** Secure Shell (SSH) Key Exchange Method Using Hybrid Streamlined NTRU Prime sntrup761 and X25519 with SHA-512: `sntrup761x25519-sha512`
- **Status:** Informational (IETF Stream)
- **Working Group / Area:** Secure Shell Maintenance (SSHM) WG / Security Area (SEC)
- **Published:** April 2026
- **Authors:** M. Friedl (OpenSSH), J. Mojzis (TinySSH), S. Josefsson
- **DOI:** `10.17487/RFC9941`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9941 documents the widely deployed post-quantum/classical hybrid SSH key exchange method **`sntrup761x25519-sha512`**, combining the small lattice-based KEM **Streamlined NTRU Prime `sntrup761`** with **X25519** (RFC 7748) and **SHA-512** (RFC 6234). Derived from RFC 8731 (`curve25519-sha256`), the hybrid construction is designed to remain secure as long as either `sntrup761` or X25519 remains secure.

Historically, this mechanism originated as `sntrup761x25519-sha512@openssh.com` (default in OpenSSH since 2022, also implemented in TinySSH). Implementations are RECOMMENDED to announce and accept `sntrup761x25519-sha512@openssh.com` as an alias for interoperability with earlier deployments.

## 2. Protocol Wire Format and Key Exchange Procedure (Section 3)

The method reuses the SSH ECDH key exchange flow and message numbers from RFC 5656 Sections 4 and 7.1 (`SSH_MSG_KEX_ECDH_INIT` / `SSH_MSG_KEX_ECDH_REPLY`, optionally referred to symbolically as `SSH_MSG_KEX_HYBRID_INIT` / `SSH_MSG_KEX_HYBRID_REPLY`):

| Value                                                         | Composition                                                              | Exact Length   |
| ------------------------------------------------------------- | ------------------------------------------------------------------------ | -------------- |
| Client ephemeral public value `Q_C` (`SSH_MSG_KEX_ECDH_INIT`) | `sntrup761` public key (1158 bytes) \|\| `K_A = X25519(a, 9)` (32 bytes) | **1190 bytes** |
| Server ephemeral value `Q_S` (`SSH_MSG_KEX_ECDH_REPLY`)       | `sntrup761` ciphertext (1039 bytes) \|\| `K_B = X25519(b, 9)` (32 bytes) | **1071 bytes** |
| Combined input to SHA-512                                     | `sntrup761` KEM shared key (32 bytes) \|\| `X25519(a, K_B)` (32 bytes)   | **64 bytes**   |
| Shared secret `K`                                             | `SHA-512(sntrup761_key \|\| x25519_shared)`                              | **64 bytes**   |

### Normative Processing Rules

- **Strict Length Validation:** Clients and servers MUST abort via `SSH_MSG_DISCONNECT` (SHOULD use reason `SSH_DISCONNECT_KEY_EXCHANGE_FAILED` per RFC 4253 Section 11.1) if `Q_C` is not exactly 1190 bytes or `Q_S` is not exactly 1071 bytes.
- **String Encoding of `K`:** Unlike RFC 5656 / RFC 8731 (which encode `K` as `mpint`), `sntrup761x25519-sha512` MUST encode the 64-byte shared secret `K` as an SSH **`string`** (4-byte big-endian length `0x00000040` followed by 64 octets) when computing the exchange hash and signature in `SSH_MSG_KEX_ECDH_REPLY`.
- **Test Vectors:** Appendix A provides a full hex test vector (`Q_C`, `Q_S`, `sntrup761` KEM key, X25519 shared secret, 64-byte concatenation, and 68-byte encoded `string` shared secret starting `00 00 00 40 42 54 58 44 ...`).

## 3. Security and IANA Considerations (Sections 4 - 5)

- **Side-Channel Mitigation:** Encoding `K` as `string` rather than `mpint` eliminates the 1-bit secret-length side channel caused by variable-length `mpint` sign padding noted in RFC 8731.
- **Deployment Recommendation:** Preferred over `curve25519-sha256` wherever the larger handshake sizes (1190 + 1071 bytes) and computation are acceptable; requires cryptographically secure randomness.
- **IANA Registration:** Added to the SSH `Key Exchange Method Names` registry:
  - Method Name: `sntrup761x25519-sha512`
  - Reference: RFC 9941
  - OK to Implement: `SHOULD`

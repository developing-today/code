# Research Supplement: RFC 8732 SSH GSS-API Key Exchange with SHA-2 (B496-B498)

- **Batch**: `21513-b374` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Sorce & H. Kario, _Generic Security Service Application Program Interface (GSS-API) Key Exchange with SHA-2_, RFC 8732 (Proposed Standard, February 2020; updates RFC 4462), https://www.rfc-editor.org/info/rfc8732/

## 1. Cryptographic Modernization of RFC 4462

RFC 4462 originally defined three SSH GSS-API key exchange methods, all coupled to SHA-1 and weak finite-field Diffie-Hellman groups (< 2048 bits). Due to practical collision risks in SHA-1 (RFC 6194) and insufficient security margins in sub-2048-bit MODP groups, RFC 8732 updates RFC 4462 to deprecate weak DH groups and introduce SHA-2 and ECDH GSS-API KEX families:

| Primitive Family                   | Groups / Curves Added                                 | Hash Pairing                                     |
| ---------------------------------- | ----------------------------------------------------- | ------------------------------------------------ |
| **MODP Diffie-Hellman** (RFC 3526) | `group14`, `group15`, `group16`, `group17`, `group18` | `SHA-256` and `SHA-512` (aligned with RFC 8268). |
| **NIST Elliptic Curves**           | `P-256`, `P-384`, `P-521`                             | Consistent with RFC 5656 curve-to-hash pairings. |
| **Montgomery Curves** (RFC 7748)   | `X25519`, `X448`                                      | SHA-2 (`SHA-256` / `SHA-512`).                   |

## 2. Generic GSS-API Key Exchange with ECDH Flow

RFC 8732 combines RFC 4462 Section 2.1 GSS-API context establishment with RFC 5656 Section 4 ECDH verification steps:

1. **Client Init (`SSH_MSG_KEXGSS_INIT`)**: Client generates an ephemeral key pair (`Q_C`), invokes `GSS_Init_sec_context()`, and sends `output_token` + `Q_C`.
2. **Optional Host Key (`SSH_MSG_KEXGSS_HOSTKEY`)**: Server verifies the received ephemeral key and may send its public host key/certificates (`K_S`).
3. **Context Loop (`SSH_MSG_KEXGSS_CONTINUE`)**: Server invokes `GSS_Accept_sec_context()` and exchanges continuation tokens with the client until the GSS-API security context completes.
4. **Completion (`SSH_MSG_KEXGSS_COMPLETE`)**: Server generates its ephemeral key pair, derives shared secret `K`, computes exchange hash `H`, signs `H` via `GSS_GetMIC(H) = MIC`, and returns `MIC`. Client verifies the server's ephemeral key, derives `K` and `H`, and authenticates the exchange via `GSS_VerifyMIC(MIC, H)`.

## 3. Security & Deployment Takeaways

1. **Disable RFC 4462 SHA-1 and 1024-bit `group1` GSS-API KEX methods** across Kerberos/enterprise SSH fleets once both clients and servers support RFC 8732.
2. **Prefer `gss-curve25519-sha256-*` or `gss-nistp256-sha256-*` over large MODP groups** for faster handshakes and resistance to fixed-prime pre-computation while preserving single-sign-on Kerberos host authentication via `GSS_VerifyMIC`.
3. **Apply all RFC 5656 Section 4 ephemeral public-key validation checks** on both sides before computing the shared secret `K`.

- **Primary Source**: S. Sorce & H. Kario, _Generic Security Service Application Program Interface (GSS-API) Key Exchange with SHA-2_, RFC 8732 (Proposed Standard, February 2020; updates RFC 4462), https://www.rfc-editor.org/info/rfc8732/
  | Primitive Family | Groups / Curves Added | Hash Pairing |
  | --- | --- | --- |
  | **NIST Elliptic Curves** | `P-256`, `P-384`, `P-521` | Consistent with RFC 5656 curve-to-hash pairings. |
  | **Montgomery Curves** (RFC 7748) | `X25519`, `X448` | SHA-2 (`SHA-256` / `SHA-512`). |

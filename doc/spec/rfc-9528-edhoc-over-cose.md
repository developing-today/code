# RFC 9528: Ephemeral Diffie-Hellman Over COSE (EDHOC)

- **RFC:** [RFC 9528](https://www.rfc-editor.org/info/rfc9528/)
- **DOI:** `10.17487/RFC9528`
- **Status:** Proposed Standard (LAKE Working Group, Security Area)
- **Published:** March 2024
- **Authors:** G. Selander, J. Preuss Mattsson, F. Palombini
- **Companion Test Vectors:** [RFC 9529](https://www.rfc-editor.org/info/rfc9529/)
- **Scope:** Specifies EDHOC, a compact, lightweight authenticated Diffie-Hellman key exchange over CBOR (RFC 8949) and COSE (RFC 9052 / RFC 9053) designed for constrained IoT environments, with built-in OSCORE security context derivation.

## 1. Protocol Structure and Message Flow

EDHOC executes between an **Initiator (I)** and a **Responder (R)** using three mandatory messages (`message_1`, `message_2`, `message_3`), an optional fourth message (`message_4`, typically omitted), and an error message (`ERR_CODE`, optional `ERR_INFO`). All messages are encoded as deterministic **CBOR Sequences** (RFC 8742 / RFC 8949 Section 4.2.1):

- **Odd messages (`message_1`, `message_3`)** are sent by Initiator `I`.
- **Even messages (`message_2`, `message_4`)** are sent by Responder `R`.
- **`message_1`:** `( METHOD, SUITES_I, G_X, C_I, ? EAD_1 )`
- **`message_2`:** `( G_Y_CIPHERTEXT_2 )` where `G_Y_CIPHERTEXT_2` is a single CBOR byte string concatenating `G_Y` and `CIPHERTEXT_2` (`PLAINTEXT_2 XOR KEYSTREAM_2`), and `PLAINTEXT_2 = ( C_R, ID_CRED_R, Signature_or_MAC_2, ? EAD_2 )`.
- **`message_3`:** `( CIPHERTEXT_3 )` where `CIPHERTEXT_3` is the COSE_Encrypt0 ciphertext of `PLAINTEXT_3 = ( ID_CRED_I, Signature_or_MAC_3, ? EAD_3 )` with `A_3 = ["Encrypt0", h'', TH_3]`. After creating `message_3`, the Initiator can immediately derive application keys and send protected application data alongside `message_3`.
- **`message_4` (optional):** `( CIPHERTEXT_4 )` encrypting `PLAINTEXT_4 = ( ? EAD_4 )` with `A_4 = ["Encrypt0", h'', TH_4]` and key/IV derived from `PRK_4e3m` (labels `8` and `9`).
- **Error message:** First CBOR item is an integer `ERR_CODE` (distinguishing it from `message_4`, which starts with a CBOR byte string). `ERR_CODE = 2` carries `SUITES_R` to negotiate a mutually supported cipher suite.

## 2. Authentication Methods (`METHOD`)

EDHOC supports four asymmetric authentication methods combining digital signatures and ephemeral-static Diffie-Hellman (providing mutual authentication, perfect forward secrecy, and identity protection):

| `METHOD` | Initiator Auth | Responder Auth | `PRK_3e2m` Derivation            | `PRK_4e3m` Derivation            |
| -------- | -------------- | -------------- | -------------------------------- | -------------------------------- |
| `0`      | Signature      | Signature      | `PRK_2e`                         | `PRK_3e2m`                       |
| `1`      | Signature      | Static DH      | `EDHOC_Extract(SALT_3e2m, G_RX)` | `PRK_3e2m`                       |
| `2`      | Static DH      | Signature      | `PRK_2e`                         | `EDHOC_Extract(SALT_4e3m, G_IY)` |
| `3`      | Static DH      | Static DH      | `EDHOC_Extract(SALT_3e2m, G_RX)` | `EDHOC_Extract(SALT_4e3m, G_IY)` |

## 3. Compact Encodings and Credentials

- **Connection Identifiers (`C_I`, `C_R`):** 1-byte values in `0x00..0x17` or `0x20..0x37` MUST be encoded as 1-byte CBOR integers (`-24..23`) rather than 2-byte CBOR byte strings (Section 3.3.2).
- **Credentials (`CRED_I`, `CRED_R`) & Identifiers (`ID_CRED_I`, `ID_CRED_R`):** Support X.509 certificates (e.g., identified by COSE header `34` / `x5t`), CWTs, and Raw Public Keys (RPKs) encoded as CWT Claims Sets (CCS, RFC 8392) identified by `kid` (COSE header `4`). When `ID_CRED_x = { 4 : kid_x }` in `PLAINTEXT_2` or `PLAINTEXT_3`, it MUST be compressed to `kid_x` (and to a 1-byte CBOR int if `kid_x` fits `-24..23`, Section 3.5.3.2).
- **External Authorization Data (`EAD_1`..`EAD_4`):** Opaque CBOR sequence of `(ead_label : int, ? ead_value : bstr)` items; only registered EAD items MAY be used (negative labels are critical; positive labels are non-critical; also supports message padding).
- **Elliptic Curve Coordinates:** EC2 ephemeral public keys (`G_X`, `G_Y`) use fixed-length x-coordinate representation with leading-zero octets preserved (Section 3.7 / RFC 9053 Section 7.1.1).

## 4. Key Schedule, Cipher Suites, and OSCORE Export

- **Transcript Hashes:** `TH_2 = H(G_Y, H(message_1))`, `TH_3 = H(TH_2, PLAINTEXT_2, CRED_R)`, `TH_4 = H(TH_3, PLAINTEXT_3, CRED_I)`.
- **PRK Chain:** `PRK_2e = EDHOC_Extract(TH_2, G_XY)` -> `PRK_3e2m` -> `PRK_4e3m` -> `PRK_out = EDHOC_KDF(PRK_4e3m, 7, TH_4, hash_len)` -> `PRK_exporter = EDHOC_KDF(PRK_out, 10, h'', hash_len)`.
- **KDF Labels (`EDHOC_KDF` / `HKDF-Expand`):** `0` (`KEYSTREAM_2`), `1` (`SALT_3e2m`), `2` (`MAC_2`), `3` (`K_3`), `4` (`IV_3`), `5` (`SALT_4e3m`), `6` (`MAC_3`), `7` (`PRK_out`), `8` (`K_4`), `9` (`IV_4`), `10` (`PRK_exporter`), `11` (`EDHOC_KeyUpdate`).
- **Selected Cipher Suites:**
  - Suite `0`: `AES-CCM-16-64-128`, `SHA-256`, MAC len 8, `X25519`, `EdDSA` (App: `AES-CCM-16-64-128` / `SHA-256`).
  - Suite `2`: `AES-CCM-16-64-128`, `SHA-256`, MAC len 8, `P-256`, `ES256` (App: `AES-CCM-16-64-128` / `SHA-256`).
  - Suite `4`: `ChaCha20/Poly1305`, `SHA-256`, `X25519`, `EdDSA`.
  - Suite `24`: `A256GCM`, `SHA-384`, `P-384`, `ES384`.
- **OSCORE Derivation (Appendix A.1):** `OSCORE Master Secret = EDHOC_Exporter(0, h'', key_len)`, `OSCORE Master Salt = EDHOC_Exporter(1, h'', salt_len)`; `C_R` maps to Client Sender ID (Server Recipient ID) and `C_I` maps to Server Sender ID (Client Recipient ID).

## 5. Security and IANA Considerations

- **Cryptographic Validation (Section 9):** Implementations MUST validate curve points (`x < p`, curve equation per NIST SP 800-56A Section 5.6.2.3), reject low-order Curve25519 points producing all-zero shared secrets, enforce minimum 8-byte MAC length, and enforce deterministic CBOR encoding.
- **IANA Registries (Section 10):** Establishes the `Ephemeral Diffie-Hellman Over COSE (EDHOC)` registry group including **EDHOC Method Types**, **EDHOC Cipher Suites**, **EDHOC Error Codes**, **EDHOC External Authorization Data**, and **EDHOC Exporter Labels**, plus EDHOC media types.

# RFC 10079: Updates to the SFrame Cipher Suites Registry

- **Document:** RFC 10079 (Proposed Standard, November 2026; updates RFC 9605)
- **Authors:** R. Barnes, E. Omara, A. Rosenberg
- **Source / Stream:** Individual Submission / IETF Stream (General Area)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10079/
- **DOI:** https://doi.org/10.17487/RFC10079
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10079 resolves two omissions in Secure Frame (SFrame, RFC 9605):

1. **Registry schema completion:** Section 8.1 of RFC 9605 omitted key cryptographic size parameters from the IANA `"SFrame Cipher Suites"` registry. RFC 10079 adds five parameter columns (`Nh`, `Nka`, `Nk`, `Nn`, `Nt`) between `Name` and `Recommended`, updates the registration template, and populates those columns for all existing entries.
2. **256-bit AES-CTR + HMAC cipher suites:** Section 4.5.1 of RFC 9605 defined compound AEAD constructions combining AES-CTR and HMAC only at the 128-bit security level (`AES-128-CTR` + `HMAC-SHA256`). RFC 10079 registers parallel 256-bit constructions using `AES-256-CTR` and `HMAC-SHA512`.

## 2. AES-256-CTR with HMAC-SHA512 Construction (Section 2)

The 256-bit compound AEAD follows the exact construction in RFC 9605 Section 4.5.1 (unauthenticated AES-CTR for encryption paired with HMAC for authentication), differing only in intermediate byte lengths:

- **Derived key length (`derive_key_salt`):** `96` bytes for `AES-256-CTR` + `HMAC-SHA512` (vs. `48` bytes for `AES-128-CTR` + `HMAC-SHA256`).
- **Encryption subkey (`Nka`):** `32` bytes (AES-256 key), leaving `64` bytes for the HMAC-SHA512 authentication subkey.
- **Initial tag length (`compute_tag`):** `64` bytes (SHA-512 output) before truncation to the suite's tag overhead `Nt`, compared to `32` bytes for HMAC-SHA256.

## 3. Updated IANA SFrame Cipher Suites Registry (Section 4)

### 3.1 Added Registry Columns (Section 4.1)

Placed between `Name` and `Recommended` (`R`):

- **`Nh`:** Hash function output size in bytes.
- **`Nka`:** Underlying encryption key size in bytes for RFC 9605 Section 4.5.1 compound AEAD suites; `"n/a"` for single-primitive AEADs (such as AES-GCM).
- **`Nk`:** Total key size in bytes for the AEAD algorithm.
- **`Nn`:** Nonce size in bytes.
- **`Nt`:** Authentication tag overhead in bytes added to plaintext.

### 3.2 Complete Registry Table (Tables 1 and 2)

| Value           | Name                         | Nh  | Nka | Nk  | Nn  | Nt  | R   | Reference           |
| --------------- | ---------------------------- | --- | --- | --- | --- | --- | --- | ------------------- |
| `0x0000`        | Reserved                     | -   | -   | -   | -   | -   | -   | RFC 9605            |
| `0x0001`        | `AES_128_CTR_HMAC_SHA256_80` | 32  | 16  | 48  | 12  | 10  | Y   | RFC 9605, RFC 10079 |
| `0x0002`        | `AES_128_CTR_HMAC_SHA256_64` | 32  | 16  | 48  | 12  | 8   | Y   | RFC 9605, RFC 10079 |
| `0x0003`        | `AES_128_CTR_HMAC_SHA256_32` | 32  | 16  | 48  | 12  | 4   | Y   | RFC 9605, RFC 10079 |
| `0x0004`        | `AES_128_GCM_SHA256_128`     | 32  | n/a | 16  | 12  | 16  | Y   | RFC 9605, RFC 10079 |
| `0x0005`        | `AES_256_GCM_SHA512_128`     | 64  | n/a | 32  | 12  | 16  | Y   | RFC 9605, RFC 10079 |
| `0x0006`        | `AES_256_CTR_HMAC_SHA512_80` | 64  | 32  | 96  | 12  | 10  | Y   | RFC 10079           |
| `0x0007`        | `AES_256_CTR_HMAC_SHA512_64` | 64  | 32  | 96  | 12  | 8   | Y   | RFC 10079           |
| `0x0008`        | `AES_256_CTR_HMAC_SHA512_32` | 64  | 32  | 96  | 12  | 4   | Y   | RFC 10079           |
| `0xF000-0xFFFF` | Reserved for Private Use     | -   | -   | -   | -   | -   | -   | RFC 9605            |

Registration procedures from RFC 9605 Section 8.1 remain unchanged; Change Controller is `IETF`.

## 4. Test Vector Verification Contract (Appendix A)

Appendix A defines deterministic test vectors (also published in JSON) for suites `0x0006`, `0x0007`, and `0x0008`:

- **Section A.1 (Compound AEAD):** Verifies `AEAD.Encrypt(key, nonce, aad, pt) == ct` and `AEAD.Decrypt(key, nonce, aad, ct) == pt` (RFC 9605 Section 4.5.1), providing intermediate `enc_key` and `auth_key` from `derive_subkeys()`.
- **Section A.2 (Full SFrame):** Verifies `encrypt(ctr, kid, metadata, pt) == ct` and `decrypt(metadata, ct) == pt` (RFC 9605 Section 4.4) with `kid = 0x0000000000000123`, `ctr = 0x0000000000004567`, `base_key = 000102030405060708090a0b0c0d0e0f`, `metadata = "IETF SFrame WG"`, and `pt = "draft-ietf-sframe-enc"`, yielding:
  - `0x0006` (`Nt = 10`): `ct = 9901234567b369e03ec6467ad505ddc84914115069280c5c797555be6e32cde6ac25bc9e`
  - `0x0007` (`Nt = 8`): `ct = 990123456797cb5644d8831ff8bdc080249990b24b569144cab2a87be22c20d97976`
  - `0x0008` (`Nt = 4`): `ct = 9901234567112a94a288b85b49ffef1d279f2830165c39d76cac8884011c`

## 5. Security Considerations (Section 3)

The IANA registry schema updates have no impact on SFrame security properties. Registering `0x0006`, `0x0007`, and `0x0008` enables deployments requiring a 256-bit security level to use the AES-CTR + HMAC compound AEAD construction.

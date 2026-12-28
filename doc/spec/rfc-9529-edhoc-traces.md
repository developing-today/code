# RFC 9529: Traces of Ephemeral Diffie-Hellman Over COSE (EDHOC)

- **RFC:** [RFC 9529](https://www.rfc-editor.org/info/rfc9529/)
- **DOI:** `10.17487/RFC9529`
- **Status:** Informational (LAKE Working Group, Security Area)
- **Published:** March 2024
- **Authors:** G. Selander, J. Preuss Mattsson, M. Serafin, M. Tiloca, M. Vucinic
- **Normative Companion:** [RFC 9528](https://www.rfc-editor.org/info/rfc9528/)
- **Scope:** Provides independently verified, byte-exact CBOR test vectors and negative test cases for EDHOC (RFC 9528) implementations.

## 1. Purpose and Verification

RFC 9529 supplies annotated end-to-end EDHOC session traces -- including raw inputs, CBOR diagnostic notation, intermediate transcript hashes, PRKs, keys, nonces, ciphertexts, OSCORE derivations, and `EDHOC_KeyUpdate` outputs -- verified across two independent implementations. Transport-level correlation prefixes (such as CoAP connection identifier prefixes or `message_1` indicators per RFC 9528 Section 3.4.1 / Appendix A.2) are omitted from the wire traces.

## 2. Valid Session Traces

### Trace 1 (Section 2): Signatures + X.509 (`x5t`), Suite `0`

- **Parameters:** `METHOD = 0` (Signature / Signature), Cipher Suite `0` (`AES-CCM-16-64-128`, `SHA-256`, `X25519`, `EdDSA`), X.509 Ed25519 certificates (`241` bytes DER) identified by COSE header `34` (`x5t`) with SHA-256 truncated to 64 bits (COSE alg `-15`).
- **Connection IDs:** `C_I = 0x2d` (1-byte CBOR int `-14`), `C_R = 0x18` (2-byte CBOR bstr `0x4118`).
- **Message Sizes:** `message_1` = `37` bytes, `message_2` = `116` bytes, `message_3` = `90` bytes, `message_4` = `9` bytes.
- **Key Outputs:**
  - `PRK_out`: `b744cb7d8a87cc0447c3350e165b250dab12ec453325abb922b30307e5c368f0`
  - `PRK_exporter`: `2aaec8fc4ab3bc3295def6b551051a2fa561424db301fa84f642f5578a6df51a`
  - `OSCORE Master Secret` (16B): `1e1c6beac3a8a1cac435de7e2f9ae7ff`
  - `OSCORE Master Salt` (8B): `ce7ab844c0106d73`
  - Client / Server OSCORE Sender IDs: `0x18` / `0x2d`
  - Also includes full `EDHOC_KeyUpdate` (label `11`) and re-derived `PRK_exporter` / OSCORE secrets plus Responder, Initiator, and Common Root Ed25519 X.509 certificates (Section 2.8).

### Trace 2 (Section 3): Static DH + CCS (`kid`), Suite Negotiation `6 -> 2`

- **Parameters:** `METHOD = 3` (Static DH / Static DH), Initiator initially proposes Suite `6`, Responder returns `error` (`02 02`, `ERR_CODE = 2`, `SUITES_R = 2`), Initiator retries with `SUITES_I = [6, 2]` selecting Suite `2` (`AES-CCM-16-64-128`, `SHA-256`, `P-256`, `ES256`, 8-byte MAC). Credentials are RPKs encoded in CWT Claims Sets (CCS, RFC 8392) identified by 1-byte `kid` (`0x32` compressed to CBOR int `-19` for Responder; `0x2b` compressed to CBOR int `-12` for Initiator).
- **Connection IDs (2nd attempt):** `C_I = 0x37` (CBOR int `-24`), `C_R = 0x27` (CBOR int `-8`).
- **Low-Overhead Message Sizes:** `message_1` (2nd) = `39` bytes, `message_2` = `45` bytes, `message_3` = `19` bytes, `message_4` = `9` bytes.
- **Key Outputs:**
  - `PRK_out`: `2c71afc1a9338a940bb3529ca734b886f30d1aba0b4dc51beeaeabdfea9ecbf8`
  - `PRK_exporter`: `e14d06699cee248c5a04bf9227bbcd4ce394de7dcb56db43555474171e6446db`
  - `OSCORE Master Secret` (16B): `f9868f6a3aca78a05d1485b35030b162`
  - `OSCORE Master Salt` (8B): `ada24c7dbfc85eeb`
  - Client / Server OSCORE Sender IDs: `0x27` / `0x37`
  - Includes full `EDHOC_KeyUpdate` (Section 3.9).

## 3. Invalid Message Test Vectors (Section 4)

RFC 9529 defines 15 negative test vectors across three failure categories that compliant implementations MUST NOT generate and MUST/MAY reject:

| Category                           | Test Cases                                                                                                                                                                                                                                                                                                                                             |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **4.1 Encoding Errors (7)**        | Surplus CBOR array wrapping `message_1`; surplus `bstr` for `C_I` (`41 0e` vs `0e`); surplus 1-element array for `SUITES_I` (`81 02` vs `02`); text string (`tstr`) for `G_X`; wrong CBOR sequence element count in `message_2` (2 items vs 1); surplus map encoding for `ID_CRED_R`; surplus `bstr` encoding for 1-byte `ID_CRED_R` (`41 32` vs `32`) |
| **4.2 Cryptography Errors (6)**    | Wrong `G_X` length for Suite `24` / P-384 (32B instead of 48B); P-256 `x >= p` (SP 800-56A Section 5.6.2.3); P-256 x-coordinate not on curve; low-order Curve25519 point producing all-zero shared secret; truncated MAC (`< 8` bytes); P-256 `G_X` missing leading-zero octet (31B vs 32B)                                                            |
| **4.3 Non-Deterministic CBOR (2)** | Non-minimal integer encoding (`METHOD = 3` encoded as 16-bit `19 00 03` vs `03`); indefinite-length array (`9f 06 02 ff` vs `82 06 02`) per RFC 8949 Section 4.2.1                                                                                                                                                                                     |

## 4. Security and IANA Considerations

- **Security:** All RFC 9528 security considerations apply. All private keys and certificates published in RFC 9529 are public test vectors and MUST NEVER be used in production.
- **IANA:** No IANA actions.

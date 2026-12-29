# RFC 9709: Encryption Key Derivation in the Cryptographic Message Syntax (CMS) Using HKDF with SHA-256

## Metadata

- **RFC:** 9709
- **Title:** Encryption Key Derivation in the Cryptographic Message Syntax (CMS) Using HKDF with SHA-256
- **Published:** January 2025
- **Author:** R. Housley (Vigil Security, LLC)
- **Status:** Proposed Standard (Internet Standards Track)
- **Stream / Working Group:** IETF / Limited Additional Mechanisms for PKIX and SMIME (LAMPS) / Security Area (SEC)
- **DOI:** `https://doi.org/10.17487/RFC9709`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9709/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Threat Model

RFC 9709 defines a deterministic key derivation mechanism for Cryptographic Message Syntax (CMS) encrypting content types:

1. `enveloped-data` (RFC 5652, Section 6) -- content-encryption key (CEK)
2. `encrypted-data` (RFC 5652, Section 8) -- content-encryption key (CEK)
3. `authenticated-enveloped-data` (RFC 5083, Section 2) -- content-authenticated-encryption key (CEK)

### 1.1 Mitigated Downgrade Attack (Roth and Strenzke, IETF 118)

Without algorithm-identifier binding, an attacker can intercept a CMS `authenticated-enveloped-data` message using AES-CCM or AES-GCM (RFC 5084), rewrite it into a CMS `enveloped-data` message using AES-CBC guess blocks, and deliver the modified message to a victim. If the victim reveals decryption output, matching blocks expose plaintext.

RFC 9709 thwarts this attack by binding the derived encryption key (`CEK'`) to the exact DER-encoded `AlgorithmIdentifier` (both OID and parameters) carried in `EncryptedContentInfo.contentEncryptionAlgorithm`:

1. Recipients advertise support by including `id-alg-cek-hkdf-sha256` (with absent parameters) in `SMIMECapabilities`.
2. Originators place `id-alg-cek-hkdf-sha256` as `contentEncryptionAlgorithm.algorithm` in `EncryptedContentInfo`, carrying the actual content-encryption or content-authenticated-encryption `AlgorithmIdentifier` inside `contentEncryptionAlgorithm.parameters`.
3. Both originator and recipient derive `CEK' = CMS_CEK_HKDF_SHA256(CEK, ContentEncryptionAlgorithmIdentifier)` using HKDF (RFC 5869) with SHA-256 (FIPS 180-4).

### 1.2 Algorithm Agility Design

RFC 9709 fixes the KDF to HKDF and the hash function to SHA-256 with no negotiation parameters. Supporting an alternative KDF or hash in the future requires assigning a new object identifier.

## 2. Key Derivation Function: `CMS_CEK_HKDF_SHA256`

### 2.1 Inputs and Output

- **IKM:** Input keying material (original CEK or content-authenticated-encryption key).
- **info:** Full DER-encoded `AlgorithmIdentifier` (including ASN.1 `SEQUENCE` tag `0x30`, length, and value) carried in `contentEncryptionAlgorithm.parameters`.
- **OKM:** Output keying material (`CEK'`), with exact byte length equal to `len(IKM)`.

### 2.2 Derivation Algorithm

```text
OKM_SIZE = len(IKM)   /* length in octets */
IF OKM_SIZE > 8160 THEN raise error
salt = "The Cryptographic Message Syntax"
PRK  = HKDF-Extract(salt, IKM)
OKM  = HKDF-Expand(PRK, info, OKM_SIZE)
```

- `salt` is the 32-octet ASCII string `"The Cryptographic Message Syntax"`.
- The upper bound `8160` octets equals `255 * 32` (the HKDF-Expand output limit for SHA-256).
- Because `info` encodes both the algorithm OID and its parameters in DER, any modification to either OID or parameters yields a different `CEK'`.

## 3. ASN.1 Identifiers, Types, and S/MIME Capabilities

### 3.1 Object Identifiers (IANA Assignments)

| Registry                                                              | Decimal | Description                       | OID                          | Reference |
| --------------------------------------------------------------------- | ------- | --------------------------------- | ---------------------------- | --------- |
| SMI Security for S/MIME Module Identifier (`1.2.840.113549.1.9.16.0`) | `80`    | `id-mod-CMS-CEK-HKDF-SHA256-2023` | `1.2.840.113549.1.9.16.0.80` | RFC 9709  |
| SMI Security for S/MIME Algorithms (`1.2.840.113549.1.9.16.3`)        | `31`    | `id-alg-cek-hkdf-sha256`          | `1.2.840.113549.1.9.16.3.31` | RFC 9709  |

### 3.2 ASN.1 Module (Appendix A, RFC 5911 Conventions)

```asn1
CMS-CEK-HKDF-SHA256-Module-2023
  { iso(1) member-body(2) us(840) rsadsi(113549) pkcs(1) pkcs-9(9)
    id-smime(16) id-mod(0) id-mod-CMS-CEK-HKDF-SHA256-2023(80) }
DEFINITIONS IMPLICIT TAGS ::=
BEGIN
EXPORTS ALL;
IMPORTS
  AlgorithmIdentifier{}, CONTENT-ENCRYPTION, SMIME-CAPS
  FROM AlgorithmInformation-2009 -- in RFC 5911
    { iso(1) identified-organization(3) dod(6) internet(1)
      security(5) mechanisms(5) pkix(7) id-mod(0)
      id-mod-algorithmInformation-02(58) } ;

id-alg-cek-hkdf-sha256 OBJECT IDENTIFIER ::=
  { iso(1) member-body(2) us(840) rsadsi(113549) pkcs(1) pkcs-9(9)
    id-smime(16) alg(3) 31 }

ContentEncryptionAlgorithmIdentifier ::=
  AlgorithmIdentifier{CONTENT-ENCRYPTION, { ... } }

cea-CEKHKDFSHA256 CONTENT-ENCRYPTION ::= {
  IDENTIFIER id-alg-cek-hkdf-sha256
  PARAMS TYPE ContentEncryptionAlgorithmIdentifier ARE required
  SMIME-CAPS { IDENTIFIED BY id-alg-cek-hkdf-sha256 }
}

SMimeCaps SMIME-CAPS ::= { cap-CMSCEKHKDFSHA256, ... }

cap-CMSCEKHKDFSHA256 SMIME-CAPS ::= {
  -- No value --
  IDENTIFIED BY id-alg-cek-hkdf-sha256
}
END
```

### 3.3 `SMIMECapabilities` Encoding (Section 4)

S/MIME clients supporting RFC 9709 SHOULD include `id-alg-cek-hkdf-sha256` in the `SMIMECapabilities` attribute (RFC 8551, Section 2.5.2), and its parameter MUST be absent. Its exact DER encoding in hex is:

```text
30 0d 06 0b 2a 86 48 86 f7 0d 01 09 10 03 1f
```

## 4. CMS Content-Type Processing Rules

### 4.1 Enveloped-Data (`RFC 5652`, Section 6) and Encrypted-Data (`RFC 5652`, Section 8)

- **Originator:**
  1. Set `EncryptedContentInfo.contentEncryptionAlgorithm.algorithm` to `id-alg-cek-hkdf-sha256`.
  2. Set `EncryptedContentInfo.contentEncryptionAlgorithm.parameters` to the DER-encoded `ContentEncryptionAlgorithmIdentifier` (algorithm OID and any optional parameters) used for encryption.
  3. Compute `CEK' = CMS_CEK_HKDF_SHA256(CEK, ContentEncryptionAlgorithmIdentifier)`.
  4. Encrypt the content (with block padding per RFC 5652 Section 6.3 if required) using `CEK'`.
- **Recipient:**
  - If `contentEncryptionAlgorithm.algorithm == id-alg-cek-hkdf-sha256`, derive `CEK'` from `CEK` and `contentEncryptionAlgorithm.parameters` and decrypt with `CEK'`.
  - Otherwise, decrypt directly with the original `CEK`.

### 4.2 Authenticated-Enveloped-Data (`RFC 5083`, Section 2)

- **Originator:**
  1. Set `contentEncryptionAlgorithm.algorithm` to `id-alg-cek-hkdf-sha256` and `parameters` to the AEAD `ContentEncryptionAlgorithmIdentifier`.
  2. Derive `CEK' = CMS_CEK_HKDF_SHA256(CEK, ContentEncryptionAlgorithmIdentifier)`.
  3. Authenticate collected attributes (AAD) and authenticated-encrypt content using `CEK'` (applying padding per RFC 5652 Section 6.3 if required).
- **Recipient:**
  - If `id-alg-cek-hkdf-sha256` is present, derive `CEK'` and use it for authenticated decryption and AAD verification; otherwise use `CEK`.

## 5. Normative Test Vectors (Appendix B)

### 5.1 Vector B.1: AES-128-GCM (`2.16.840.1.101.3.4.1.6`)

- **IKM:** `c702e7d0a9e064b09ba55245fb733cf3`
- **Parameters:** `GCMParameters { aes-nonce = 0x5c79058ba2f43447639d29e2, aes-ICVlen = omitted (DEFAULT 12) }`
- **DER-encoded AlgorithmIdentifier (`info`):** `301b0609608648016503040106300e040c5c79058ba2f43447639d29e2`
- **OKM (`CEK'`):** `2124ffb29fac4e0fbbc7d5d87492bff3`

### 5.2 Vector B.2: AES-128-CBC (`2.16.840.1.101.3.4.1.2`)

- **IKM:** `c702e7d0a9e064b09ba55245fb733cf3`
- **Parameters:** `AES-IV = 0x651f722ffd512c52fe072e507d72b377`
- **DER-encoded AlgorithmIdentifier (`info`):** `301d06096086480165030401020410651f722ffd512c52fe072e507d72b377`
- **OKM (`CEK'`):** `9cd102c52f1e19ece8729b35bfeceb50`

## 6. Security, Privacy, and Operational Considerations

- **Tamper Resistance:** Stripping `id-alg-cek-hkdf-sha256` causes the recipient to skip derivation (denial of decryption, no plaintext leak). Altering `parameters` produces a different `CEK'`, preventing plaintext recovery.
- **Key Protection and Entropy:** Implementations MUST protect both `CEK` and `CEK'` and MUST generate keys with a cryptographically secure PRNG (RFC 4086).
- **Privacy (`AuthAttributes`):** `AuthAttributes` SHOULD NOT include the `message-digest` attribute because an unencrypted plaintext hash enables content tracking and candidate matching.
- **Operational Spam/Phishing Mitigation:** Because servers cannot inspect encrypted plaintext, receivers ought to apply alternate controls (such as rejecting unsolicited encrypted messages from non-approved originators) without disclosing keying material.

## 7. References

- **Normative:** FIPS 180-4, RFC 2119, RFC 5083, RFC 5652, RFC 5869, RFC 8174, RFC 8551, ITU-T X.680, ITU-T X.690.
- **Informative:** RFC 3852, RFC 4086, RFC 5084, RFC 5911, Roth & Strenzke (IETF 118, LAMPS, Nov 2023).

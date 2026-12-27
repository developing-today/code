# RFC 9629: Using Key Encapsulation Mechanism (KEM) Algorithms in the Cryptographic Message Syntax (CMS)

## Document Metadata

| Field                | Value                                                                                        |
| -------------------- | -------------------------------------------------------------------------------------------- |
| RFC Number           | RFC 9629                                                                                     |
| Title                | Using Key Encapsulation Mechanism (KEM) Algorithms in the Cryptographic Message Syntax (CMS) |
| Category             | Standards Track (Proposed Standard)                                                          |
| Published            | August 2024                                                                                  |
| Updates              | RFC 5652                                                                                     |
| Authors              | R. Housley (Vigil Security), J. Gray (Entrust), T. Okubo (Penguin Securities)                |
| Working Group / Area | LAMPS / Security (SEC)                                                                       |
| Stream               | IETF                                                                                         |
| DOI                  | 10.17487/RFC9629                                                                             |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9629/                                                     |

## 1. Overview and Scope

RFC 9629 updates Cryptographic Message Syntax (CMS, RFC 5652) to support Key Encapsulation Mechanism (KEM) algorithms -- including post-quantum KEMs -- for store-and-forward content encryption and authentication across CMS `EnvelopedData` (RFC 5652), `AuthenticatedData` (RFC 5652), and `AuthEnvelopedData` (RFC 5083).

A KEM provides three primitives:

- `KeyGen() -> (pk, sk)` (recipient MUST implement)
- `Encapsulate(pk) -> (ct, ss)` (originator MUST implement)
- `Decapsulate(sk, ct) -> ss` (recipient MUST implement)

## 2. Processing Flow (Section 2)

1. **Originator**:
   - Generates a random Content-Encryption Key (CEK) or Content-Authenticated-Encryption Key (CAEK) shared by all recipients.
   - For each recipient: runs `Encapsulate(pk)` to produce ciphertext `kemct` and pairwise shared secret `ss`; feeds `ss` and contextual `CMSORIforKEMOtherInfo` (including optional `ukm`) into the KDF to derive a pairwise Key-Encryption Key (KEK); wraps the CEK/CAEK with the KEK to form `encryptedKey`.
   - Encrypts the CMS content once with the CEK/CAEK.
2. **Recipient**:
   - Runs `Decapsulate(sk, kemct)` to recover `ss`.
   - Re-derives the pairwise KEK via the KDF with `CMSORIforKEMOtherInfo`.
   - Unwraps `encryptedKey` with the KEK to obtain the CEK/CAEK and decrypts the CMS content.

## 3. `KEMRecipientInfo` Structure (Section 3)

`KEMRecipientInfo` is carried inside CMS `OtherRecipientInfo` (RFC 5652 Section 6.2.5) under OID `id-ori-kem`:

- `id-ori OBJECT IDENTIFIER ::= { 1 2 840 113549 1 9 16 13 }`
- `id-ori-kem OBJECT IDENTIFIER ::= { id-ori 3 }` (`1.2.840.113549.1.9.16.13.3`)

```asn1
KEMRecipientInfo ::= SEQUENCE {
    version      CMSVersion, -- MUST be 0
    rid          RecipientIdentifier,
    kem          KEMAlgorithmIdentifier,
    kemct        OCTET STRING,
    kdf          KeyDerivationAlgorithmIdentifier,
    kekLength    INTEGER (1..65535),
    ukm      [0] EXPLICIT UserKeyingMaterial OPTIONAL,
    wrap         KeyEncryptionAlgorithmIdentifier,
    encryptedKey EncryptedKey
}
```

### Field Requirements

- **`version`**: MUST be `0`.
- **`rid`**: Identifies the recipient's KEM public key via `issuerAndSerialNumber` or `subjectKeyIdentifier`. Recipient X.509v3 certificates containing a `keyUsage` extension MUST assert `keyEncipherment`. Recipients MUST support both `rid` choices; originators MUST support at least one.
- **`kem` / `kemct`**: KEM algorithm identifier (`AlgorithmIdentifier{ KEM-ALGORITHM, {...} }`) and encapsulated ciphertext.
- **`kdf` / `kekLength`**: Key derivation algorithm and exact KEK output length in octets (`1..65535`); implementations MUST confirm `kekLength` matches the `wrap` algorithm.
- **`ukm`**: Optional context input (`UserKeyingMaterial`) passed into KDF `info`. Implementations that do not support `ukm` SHOULD gracefully discontinue processing when it is present.
- **`wrap` / `encryptedKey`**: Key-encryption algorithm and wrapped CEK/CAEK.

## 4. Key Derivation Conventions (Section 5)

Using HKDF terminology (RFC 5869), an acceptable KDF MUST accept `IKM` (pairwise `ss`), `L` (`kekLength` octets), and `info` (DER-encoded `CMSORIforKEMOtherInfo`), and MAY accept a `salt` parameter carried in `KeyDerivationAlgorithmIdentifier`. All supplied inputs MUST influence the output `OKM` (the KEK).

```asn1
CMSORIforKEMOtherInfo ::= SEQUENCE {
    wrap      KeyEncryptionAlgorithmIdentifier,
    kekLength INTEGER (1..65535),
    ukm   [0] EXPLICIT UserKeyingMaterial OPTIONAL
}
```

## 5. Security Considerations (Section 7)

- **IND-CCA2 requirement**: Because recipient KEM public keys are carried in long-lived X.509 certificates and reused across many messages, the KEM MUST provide IND-CCA2 security (for example, via a Fujisaki-Okamoto transform). Single-use KEMs are unsuitable.
- **No data origin authentication**: KEMs do not authenticate the originator; `AuthenticatedData` with KEM delivers integrity from an unknown source unless paired with signatures.
- **Strict key and secret hygiene**: Originators MUST generate a fresh KEM shared secret `ss` (and fresh randomness) per recipient and discard `ss` and ephemeral randomness immediately after building `KEMRecipientInfo`; recipients MUST discard `ss` immediately after deriving the KEK. `IKM` MUST NOT be reused for any other purpose.
- **Matched security levels**: The KDF, `wrap` algorithm, and KEK size SHOULD match or exceed the KEM security level; effective protection is bounded by the weakest algorithm in the chain (KEM, KDF, KEK wrap, or CEK/CAEK/MAC). Random keys MUST be generated with a quality CSPRNG (RFC 4086).

## 6. ASN.1 Modules and IANA Considerations (Sections 6 and 8)

RFC 9629 defines two ASN.1 modules (`KEMAlgorithmInformation-2023` with `EXPLICIT TAGS` defining `KEM-ALGORITHM` CLASS, and `CMS-KEMRecipientInfo-2023` with `IMPLICIT TAGS`) and registers three IANA OIDs:

| IANA Registry                                            | Base OID                   | Decimal | Identifier                            |
| -------------------------------------------------------- | -------------------------- | ------- | ------------------------------------- |
| SMI Security for S/MIME Other Recipient Info Identifiers | `1.2.840.113549.1.9.16.13` | `3`     | `id-ori-kem`                          |
| SMI Security for PKIX Module Identifier                  | `1.3.6.1.5.5.7.0`          | `109`   | `id-mod-kemAlgorithmInformation-2023` |
| SMI Security for S/MIME Module Identifier                | `1.2.840.113549.1.9.16.0`  | `77`    | `id-mod-cms-kemri-2023`               |

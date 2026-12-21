# RFC 9629: Using Key Encapsulation Mechanism (KEM) Algorithms in the Cryptographic Message Syntax (CMS)

- **Track / Matrix Cells**: Track B (`B349`-`B351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b264` (`code-producer-seat`)
- **Primary Sources**:
  - R. Housley, J. Gray, T. Okubo, "Using Key Encapsulation Mechanism (KEM) Algorithms in the Cryptographic Message Syntax (CMS)", RFC 9629, August 2024 (Standards Track, updates RFC 5652): https://www.rfc-editor.org/info/rfc9629/
  - Hadamard Post-Quantum Standards Tracker -- RFC 9629 (`id-ori-kem` / RFC 9690 / RFC 9936): https://hadamard.com/post-quantum-tracker/rfc-9629/

## 1. Motivation: Post-Quantum Key Management in CMS / S/MIME

Traditional CMS (`RFC 5652`) key management structures (`KeyTransRecipientInfo` for RSA key transport and `KeyAgreeRecipientInfo` for Diffie-Hellman key agreement) do not natively model **Key Encapsulation Mechanisms (KEMs)** such as post-quantum **ML-KEM** (`RFC 9936`) or **RSA-KEM** (`RFC 9690`). Because S/MIME encrypted email archives and CMS-signed/encrypted payloads are prime harvest-now-decrypt-later (HNDL) targets, the IETF LAMPS working group standardized `RFC 9629` to define a clean, algorithm-agile `KEMRecipientInfo` container carried inside CMS `OtherRecipientInfo`.

## 2. `KEMRecipientInfo` Structure and `id-ori-kem`

Rather than breaking existing CMS `RecipientInfo` ASN.1 tags, `RFC 9629` uses the `OtherRecipientInfo` extension point (`RFC 5652` Section 6.2.5) identified by the IANA-registered OID `id-ori-kem` (value `3` under `1.2.840.113549.1.9.16.13`, SMI Security for S/MIME Other Recipient Info Identifiers).

Core fields of `KEMRecipientInfo`:

- **`version`**: CMS syntax version; MUST be `0`.
- **`rid`**: `RecipientIdentifier` (IssuerAndSerialNumber or SubjectKeyIdentifier) naming the recipient's public key.
- **`kem`**: `KEMAlgorithmIdentifier` identifying the KEM algorithm (e.g., ML-KEM-768, ML-KEM-1024, RSA-KEM).
- **`kemct`**: Octet string carrying the KEM encapsulation ciphertext produced for this recipient.
- **`kdf`**: `KeyDerivationAlgorithmIdentifier` specifying the KDF (plus optional salt parameter) that transforms the pairwise shared keying material (`ss`) into a symmetric Key-Encryption Key (KEK).
- **`kekLength`**: Exact length `L` in octets of the derived KEK; implementations MUST verify that `L` matches the key size required by `wrap`.
- **`ukm`**: Optional `UserKeyingMaterial` octet string mixed into KDF contextual input.
- **`wrap`**: `KeyEncryptionAlgorithmIdentifier` identifying the symmetric key-wrap algorithm (e.g., AES Key Wrap) used to encrypt the content-encryption key.
- **`encryptedKey`**: The wrapped Content-Encryption Key (CEK) or Content-Authenticated-Encryption Key (CAEK).

## 3. Originator and Recipient Processing Pipeline

Every recipient in a CMS `EnvelopedData` or `AuthEnvelopedData` message receives the same randomly generated CEK/CAEK:

1. **Originator Encapsulation**:
   - Generate a fresh random CEK (or CAEK).
   - For each recipient, invoke `KEM.Encapsulate(recipient_pubkey)` to obtain a pairwise shared key `ss` and ciphertext `kemct`.
   - Construct the DER-encoded `CMSORIforKEMOtherInfo` structure binding `wrap`, `kekLength`, and optional `ukm`.
   - Run `KDF(IKM = ss, L = kekLength, info = DER(CMSORIforKEMOtherInfo))` to derive a pairwise KEK.
   - Wrap the CEK/CAEK under the KEK with the `wrap` algorithm to produce `encryptedKey`.
2. **Recipient Decapsulation**:
   - Locate matching `KEMRecipientInfo` via `rid` and verify `version == 0`.
   - Invoke `KEM.Decapsulate(recipient_privkey, kemct)` to recover `ss`.
   - Independently construct `CMSORIforKEMOtherInfo`, validate `kekLength` against `wrap`, derive the KEK, unwrap the CEK/CAEK, and decrypt the CMS content.

## 4. Security Properties and Implementation Pitfalls

1. **IND-CCA2 KEM Requirement**: Because multiple recipients share the same CEK/CAEK and an attacker can submit modified ciphertexts to a recipient oracle, `RFC 9629` mandates that the KEM algorithm be secure against adaptive chosen-ciphertext attacks (IND-CCA2) and that the key-wrap algorithm provide both confidentiality and integrity protection.
2. **Strict `kekLength` Consistency**: Failing to verify that `kekLength` matches the exact key size of `wrap` can permit KDF output truncation or algorithm substitution attacks.
3. **KDF Binding Scope**: `CMSORIforKEMOtherInfo` binds `wrap`, `kekLength`, and optional `ukm`, preventing cross-algorithm KEK confusion across different wrap ciphers. However, `EnvelopedData` alone does not authenticate content or recipient lists; deployments requiring authenticated encryption should pair `KEMRecipientInfo` with `AuthEnvelopedData` (`RFC 5083`).
4. **Standards Ecosystem**: `RFC 9629` is the foundational layer consumed directly by `RFC 9690` (RSA-KEM in CMS, Feb 2025) and `RFC 9936` (ML-KEM in CMS, Mar 2026).

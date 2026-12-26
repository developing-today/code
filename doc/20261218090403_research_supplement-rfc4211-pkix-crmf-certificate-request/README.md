# RFC 4211 -- Internet X.509 PKI Certificate Request Message Format (CRMF)

- **Track / Cells**: Track B (`B451`, `B452`, `B453`)
- **Primary Source**: J. Schaad, _RFC 4211: Internet X.509 Public Key Infrastructure Certificate Request Message Format (CRMF)_ (Standards Track, September 2005): https://www.rfc-editor.org/info/rfc4211/

## Purpose & Comparison with PKCS #10 (RFC 2986)

While PKCS #10 (RFC 2986) requires the requesting entity to sign the certification request with its own private key, **CRMF (RFC 4211)** supports a broader set of X.509 enrollment workflows used by CMP (RFC 4210) and CMC (RFC 5272), including **encryption-only keys** (key encipherment and key agreement), **CA/RA-generated keys**, and **key archival/recovery**.

### 1. `CertReqMsg` Structure (Section 3)

Each `CertReqMsg` contains:

1. **`certReq` (`CertRequest`)**: Carries a `certReqId`, a **`CertTemplate`** (optional fields for requested `version`, `serialNumber`, `signingAlg`, `issuer`, `validity` (`notBefore`/`notAfter`), `subject`, `publicKey` -- omitted when the RA/CA generates the key -- and X.509v3 `extensions`), and optional **`Controls`** (e.g., `regToken`, `authenticator`, `pkiPublicationInfo`, `pkiArchiveOptions`, `oldCertId` for certificate updates).
2. **`popo` (`ProofOfPossession`, optional)**: Renamed from `pop` in RFC 2511 to avoid field-name collisions. Proves possession of the private key matching `publicKey`.
3. **`regInfo` (optional)**: Additional registration attribute-value pairs added by the Subject or Registration Authority (RA).

### 2. Proof-of-Possession (`popo`) Modes (Section 4)

CRMF defines four `ProofOfPossession` choices:

- **`raVerified`**: Asserts that the RA has already verified PoP out of band. A requestor MUST NOT set `raVerified`, and a CA MUST NOT accept it unless authenticated by a trusted RA.
- **`signature`**: Direct signature PoP for signing keys (analogous to PKCS #10).
- **`keyEncipherment`**: For encryption keys (e.g., RSA key transport), supporting direct `thisMessage` (deprecated `EncryptedValue` in favor of CMS `EnvelopedData`), **`encrCert`** (the CA returns the issued certificate encrypted under the subject's public key so only the private-key holder can decrypt it), or **`challengeResponse`** (indirect challenge-response where the second message hashes the decrypted challenge bound to subject identity, never signing raw random bytes).
- **`keyAgreement`**: For Diffie-Hellman and other key-agreement algorithms (requiring static DH PoP support per RFC 2875 for DH keys).

### 3. Security Considerations

- **Substitution prevention**: In indirect `challengeResponse` PoP, the initial enrollment message's proof of identity MUST bind to the requested public key so an attacker cannot substitute their own public key mid-exchange.
- **Key archival**: When `pkiArchiveOptions` requests server-side private-key archival, the encrypted key must use `id-ct-encKeyWithID` (`EnvelopedData`) to bind the archived private key to the subject's identity.
- **Primary Source**: J. Schaad, _RFC 4211: Internet X.509 Public Key Infrastructure Certificate Request Message Format (CRMF)_ (Standards Track, September 2005): https://www.rfc-editor.org/info/rfc4211/

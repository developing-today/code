# RFC 9810: Internet X.509 Public Key Infrastructure -- Certificate Management Protocol (CMP)

## 1. Document Metadata

- **Identifier:** RFC 9810
- **Title:** Internet X.509 Public Key Infrastructure -- Certificate Management Protocol (CMP)
- **Status:** Proposed Standard (July 2025)
- **Authors:** H. Brockhaus, D. von Oheimb, M. Ounsworth, J. Gray
- **Working Group / Area:** IETF LAMPS, Security (SEC) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9810/
- **Obsoletes:** RFC 4210 (and, together with RFC 9811, obsoletes RFC 9480)
- **Updates:** RFC 5912 (Appendix F updates Section 9)

## 2. Scope and Major Changes Over RFC 4210 / RFC 9480

RFC 9810 specifies the core Internet X.509 v3 Certificate Management Protocol (CMP) for online interactions between end entities, Registration Authorities (RAs), Key Generation Authorities (KGAs), and Certification Authorities (CAs). Major updates consolidated in RFC 9810 include:

- **CMP Version 3 (`cmp2021(3)`):** Introduced alongside backward-compatible `cmp2000(2)` when a transaction requires `EnvelopedData` (replacing deprecated `EncryptedValue`), explicit `hashAlg` in `CertStatus` (`certConf`), `POPOPrivKey` with `agreeMAC`, or `RootCaKeyUpdateContent` in `ckuann` messages. Clients SHOULD keep `pvno` at `cmp2000(2)` unless `cmp2021(3)` syntax is needed.
- **Key Generation Authority (KGA):** Formalizes the optional KGA role (Section 3.1.1.4) for centralized key generation and defines delegation EKUs (`id-kp-cmcCA` `.27`, `id-kp-cmcRA` `.28`, `id-kp-cmKGA` `.32` under `id-kp`).
- **Post-Quantum / KEM Support:** Adds Proof-of-Possession (POP) for KEM keys (`keyEncipherment` choice of `ProofOfPossession`), KEM key management in CMS `EnvelopedData` (RFC 9629), and MAC-based message protection using `id-KemBasedMac` (`1.2.840.113533.7.66.16`) with `id-it-KemCiphertextInfo` (`{id-it 24}`).
- **Extended Polling & General Messages:** Extends `pollReq`/`pollRep` to `p10cr`, `certConf`, `rr`, `genm`, and `error` messages, and adds general message types for CA certificates (`{id-it 17}`), root CA updates (`{id-it 20}`/`{id-it 18}`), certificate request templates (`{id-it 19}`), and CRL update retrieval (`{id-it 22}`/`{id-it 23}`).

## 3. Core PKIMessage and Header Structure

Every CMP message uses `PKIMessage`:

- `header` (`PKIHeader`): carries `pvno` (`cmp1999(1)`, `cmp2000(2)`, `cmp2021(3)`), `sender`, `recipient`, `messageTime`, `protectionAlg`, `senderKID` (SHOULD be used), `recipKID`, `transactionID` (RECOMMENDED 128-bit random; MUST be populated when `KemCiphertextInfo` is used), `senderNonce`/`recipNonce` (128-bit replay protection), `freeText`, and `generalInfo`.
- `body` (`PKIBody`): CHOICE of 27 message types (`ir [0]`/`ip [1]`, `cr [2]`/`cp [3]`, `p10cr [4]`, `popdecc [5]`/`popdecr [6]`, `kur [7]`/`kup [8]`, `krr [9]`/`krp [10]`, `rr [11]`/`rp [12]`, `ccr [13]`/`ccp [14]`, `ckuann [15]`, `cann [16]`, `rann [17]`, `crlann [18]`, `pkiconf [19]`, `nested [20]`, `genm [21]`/`genp [22]`, `error [23]`, `certConf [24]`, `pollReq [25]`/`pollRep [26]`).
- `protection` (`PKIProtection`, OPTIONAL): MAC or digital signature over DER-encoded `ProtectedPart { header, body }`.
- `extraCerts` (OPTIONAL): auxiliary certificates to aid path validation.

Key `generalInfo` header extensions:

- `id-it-implicitConfirm` (`{id-it 13}`): waives explicit `certConf` if echoed by CA/RA.
- `id-it-confirmWaitTime` (`{id-it 14}`): `GeneralizedTime` deadline before CA revokes unconfirmed certificate.
- `id-it-origPKIMessage` (`{id-it 15}`): original end-entity `PKIMessage`(s) preserved when an RA modifies a request.
- `id-it-certProfile` (`{id-it 21}`): profile name(s) mapped positionally to `CertReqMsg` or `GenMsgContent` items.
- `id-it-KemCiphertextInfo` (`{id-it 24}`): carries `KemCiphertextInfo { kem, ct }` for KEM-based MAC protection.

## 4. Message Protection and KEM-Based MAC

Four `PKIProtection` mechanisms are defined:

1. **Shared Secret MAC:** `id-PasswordBasedMac` (`1.2.840.113533.7.66.13`, with mandatory OWF key expansion when `K > H`) or modern MAC options from RFC 9481 Section 6.1.
2. **DH Key Pair MAC:** `id-DHBasedMac` (`1.2.840.113533.7.66.30`).
3. **Digital Signature:** Signature over `ProtectedPart` using algorithms from RFC 9481 Section 3.
4. **KEM-Based MAC (`id-KemBasedMac`, `1.2.840.113533.7.66.16`):** Verifier encapsulates fresh `(ct, ss)` against signer's IND-CCA2 KEM public key and sends `ct` in `KemCiphertextInfo`; signer decapsulates `ss`, derives `ssk = KDF(ss, len, DER(KemOtherInfo))` where `KemOtherInfo` binds `staticString = "CMP-KEM"`, `transactionID`, and optional `kemContext`, and computes the MAC. Fresh `(ct, ss)` MUST be generated per PKI management operation.

## 5. Proof-of-Possession (POP) and Encrypted Values

CAs/RAs MUST enforce POP of private keys:

- **Signing keys:** `POPOSigningKey` (`signature [1]`).
- **Encryption, Key Agreement, and KEM keys:** `POPOPrivKey` (`keyEncipherment [2]` or `keyAgreement [3]`), encouraging the indirect encrypted-certificate method (`subsequentMessage = encrCert(0)`), where the CA encrypts the issued certificate in CMS `EnvelopedData` and the end entity proves decryption by returning `certHash` in `certConf`. Direct challenge-response (`popdecc`/`popdecr` using `encryptedRand` in `EnvelopedData` under `cmp2021`) and key-archival inclusion (`encryptedKey [4]` in `EnvelopedData`) are also specified.
- **RA attestation:** Only an RA may set `raVerified [0]`, and only after validating POP or verifying private-key possession by other means.

## 6. Root CA Key Update, Confirmation, and Polling

- **Root CA Key Update:** `RootCaKeyUpdateContent` replaces deprecated `CAKeyUpdAnnContent`, carrying `newWithNew` plus optional `newWithOld` and `oldWithNew` link certificates (announced via `ckuann` or fetched via `genm {id-it 20}` / `genp {id-it 18}`).
- **Certificate Confirmation (`certConf`):** Uses `CertStatus { certHash, certReqId, statusInfo, hashAlg }`. Omitting a `CertStatus` entry rejects that certificate; `hashAlg` (`cmp2021`) supports signature algorithms that do not fix a digest algorithm.
- **Polling:** Any `waiting` status in `ip`/`cp`/`kup`/`krp`/`ccp` or `error` triggers `pollReq` (using `certReqId` or `-1` for the full response) and `pollRep` (`checkAfter` seconds).

## 7. Security and IANA Considerations

- **CT Log Restriction for Indirect POP (Section 8.11):** CAs supporting indirect POP MUST NOT publish final certificates to Certificate Transparency (CT) logs (RFC 9162) prior to receiving `certConf` with a valid `certHash` (CT precertificates are permitted, and unconfirmed certificates MUST be revoked).
- **Forward Secrecy & Key Separation:** Because CMS `EnvelopedData` lacks PFS, transport CMP over TLS/DTLS or IPsec when carrying long-term secrets (centrally generated private keys or revocation passphrases). CAs should not reuse certificate signing keys for CMP message protection or TLS.
- **IANA:** Registers `id-mod-cmp2023-02` (decimal `116`) in `SMI Security for PKIX Module Identifier`, registers `id-it-KemCiphertextInfo` (decimal `24`) in `SMI Security for PKIX CMP Information Types`, and updates SMI references from RFC 2510/4210/9480 to RFC 9810.

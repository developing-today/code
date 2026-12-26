# RFC 9810 Living Specification: Internet X.509 PKI Certificate Management Protocol (CMP)

- **Batch / Track**: `21513-b700` / Track H (`H925-H927`)
- **Primary Source**: [RFC 9810](https://www.rfc-editor.org/info/rfc9810/) -- _Internet X.509 Public Key Infrastructure -- Certificate Management Protocol (CMP)_ (IETF Standards Track, Proposed Standard, July 2025; H. Brockhaus, D. von Oheimb, M. Ounsworth, J. Gray; LAMPS WG, SEC Area; DOI `10.17487/RFC9810`)
- **Obsoletes / Updates**: Obsoletes RFC 4210; together with [RFC 9811](https://www.rfc-editor.org/info/rfc9811/), obsoletes RFC 9480; Appendix F updates Section 9 of RFC 5912
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Consolidation (CMPv3 / `cmp2021`)

RFC 9810 consolidates the Internet X.509 Public Key Infrastructure Certificate Management Protocol (CMP) into a self-contained Standards Track specification, incorporating Section 2 and Appendix A.2 of RFC 9480 (CMP Updates) and adding support for Key Encapsulation Mechanism (KEM) keys. CMP defines ASN.1 DER-encoded protocol messages for online X.509 v3 certificate lifecycle management among End Entities (EEs), Registration Authorities (RAs), Certification Authorities (CAs), and Key Generation Authorities (KGAs).

### 1.1 Key Architectural Evolution from RFC 4210 and RFC 9480

1. **Protocol Version 3 (`cmp2021(3)`)**: Introduces `pvno` version `3` alongside `cmp1999(1)` and `cmp2000(2)` whenever a transaction relies on `EnvelopedData` (CMS) instead of the deprecated `EncryptedValue` structure for centrally generated private keys, encrypted certificates, or revocation passphrases.
2. **Crypto Agility and Post-Quantum Readiness**:
   - Adds Proof-of-Possession (POP) handling for **KEM keys** (Section 4.3.4) alongside signature, encryption, and key-agreement keys.
   - Adds optional `hashAlg` in `CertStatus` so certificate confirmation (`certConf`) works with signature algorithms (including post-quantum schemes) that do not implicitly fix a single hash algorithm for `certHash`.
   - Delegates the mandatory algorithm profile to RFC 9481 (CMP Algorithms).
3. **Extended Polling and General Messages**: Extends application-level `pollReq`/`pollRep` polling across all PKI management transactions (including `p10cr`, `certConf`, `rr`, `genm`, and `error`) and adds general message (`genm`/`genp`) types for CA certificates, root CA updates, certificate request templates, and CRL updates.
4. **PKI Entity EKUs and Batch Protection**: Defines Extended Key Usages for CMP server roles (RA, CA, KGA) and extends multiple/nested message protection for batch processing.

## 2. Core Message Envelope (`PKIMessage`)

Every CMP exchange transfers DER-encoded `PKIMessage` structures whose transactions are correlated across stateless transports by `transactionID` in `PKIHeader`:

```asn1
PKIMessage ::= SEQUENCE {
    header       PKIHeader,
    body         PKIBody,
    protection   [0] PKIProtection OPTIONAL,
    extraCerts   [1] SEQUENCE SIZE (1..MAX) OF CMPCertificate OPTIONAL
}

PKIHeader ::= SEQUENCE {
    pvno         INTEGER { cmp1999(1), cmp2000(2), cmp2021(3) },
    sender       GeneralName,
    recipient    GeneralName,
    ...
}
```

### 2.1 Core Lifecycle Operations

| Operation Family                     | Representative Messages                                                         | Role / Notes                                                                                               |
| ------------------------------------ | ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Initial Registration / Certification | `ir`/`ip`, `cr`/`cp`, `p10cr`, `kur`/`kup`, `ccr`/`ccp`                         | Enrollment via CRMF (RFC 4211 / RFC 9045) or PKCS#10; supports centralized and basic authenticated schemes |
| Confirmation & Polling               | `certConf`/`pkiconf`, `pollReq`/`pollRep`                                       | Supports explicit or implicit confirmation; uniform delayed-delivery polling                               |
| Revocation & Recovery                | `rr`/`rp`, `krp`                                                                | Revocation requests and centralized key-pair recovery                                                      |
| Announcements & Discovery            | `[15]` CA Key Update, `[16]` Cert, `[17]` Revocation, `[18]` CRL, `genm`/`genp` | Pushed CA announcements or EE-polled PKI information requests                                              |

## 3. Security Considerations and Platform Mapping

- **Security Domains (Section 8)**: Addresses perfect forward secrecy, strict separation of certificate-signing keys from CMP message-protection keys, entropy of nonces/shared secrets, recurring usage of KEM keys for message protection, trust-anchor provisioning via CMP messages, and authorizing requests for certificates carrying sensitive EKUs (linking directly to RFC 9809).
- **Mapping to `developing-today/code`**: Provides the reference X.509 lifecycle state machine (enrollment, key update, confirmation, polling, revocation, and KEM POP) for automated node/service certificate management in `fleet` and `id-sync` TLS mutual-authentication domains.

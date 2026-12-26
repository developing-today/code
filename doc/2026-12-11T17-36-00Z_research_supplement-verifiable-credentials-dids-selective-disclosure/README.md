# Research Supplement: Decentralized Identifiers, Verifiable Credentials, and Selective Disclosure (Track E: E31-E33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E31 W3C DID Core and practical DID methods did:key and did:plc, E32 W3C Verifiable Credentials Data Model 2.0, E33 IETF SD-JWT selective disclosure and capability-vs-identity boundaries)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID relies on cryptographic keys and capability delegations for authorization, yet users and federated spaces still encounter external identity proofs (organization membership, age/role attestations, cross-platform handles):

1. How do W3C DID Core methods (`did:key`, `did:plc`) trade off offline self-certifying simplicity against key rotation and human-readable recovery?
2. How does the W3C Verifiable Credentials Data Model 2.0 structure issuer-holder-verifier trust without calling home to the issuer on every presentation?
3. How does IETF SD-JWT enable selective attribute disclosure, and where should ID prefer bearer/delegated capabilities over identity credentials?

## 2. Primary Source Findings

### 2.1 W3C DID Core: `did:key` vs. `did:plc` (E31)

W3C DID Core defines a URI scheme (`did:<method>:<method-specific-id>`) resolving to a DID Document containing verification methods (public keys) and service endpoints (see [W3C DID Core 1.0 Recommendation](https://www.w3.org/TR/did-core/)).

- **`did:key` (purely self-certifying)**: Encodes a multicodec public key directly in the identifier string with zero network resolution and zero registry dependency, at the cost of no key rotation (see [W3C CCG did:key Specification](https://w3c-ccg.github.io/did-key-spec/)).
- **`did:plc` (audited rotation log)**: Used by AT Protocol/Bluesky, `did:plc` derives the DID from the hash of a signed genesis operation and supports key rotation and handle updates via a compact append-only signed operation log (see [did-method-plc Repository](https://github.com/did-method-plc/did-method-plc)).

### 2.2 Verifiable Credentials Data Model 2.0 (E32)

The W3C Verifiable Credentials Data Model 2.0 separates three roles: an **Issuer** signs claims about a subject, a **Holder** stores the credential locally, and a **Verifier** validates the cryptographic proof offline against the issuer's public key without notifying the issuer per presentation (see [W3C Verifiable Credentials Data Model 2.0](https://www.w3.org/TR/vc-data-model-2.0/)).

- **Revocation without tracking**: Rather than online per-check callbacks that reveal where a user logs in, modern VC profiles use compressed bitstring status lists fetched in bulk and cached by verifiers.

### 2.3 Selective Disclosure with SD-JWT (E33)

IETF SD-JWT replaces individual JSON claim values inside a signed JWT with salted cryptographic digests (`_sd`), attaching the cleartext `(salt, claim_name, claim_value)` disclosures outside the signature so a holder can reveal only the minimal subset of attributes required by a verifier (see [IETF SD-JWT Specification](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-selective-disclosure-jwt)).

- **Holder binding**: Combining SD-JWT with a Key Binding JWT (`kb-jwt`) proves live possession of the holder's private key to mitigate replay across verifiers.
- **Capabilities vs. identity**: Credentials prove _who_ a holder is or _what_ an issuer attested, whereas capabilities prove _authority to act_ on a specific resource without ambient identity checks.

## 3. Comparative Summary

| Identifier / Proof      | Offline Verification           | Key Rotation              | Selective Disclosure          | Best Fit in ID                                      |
| ----------------------- | ------------------------------ | ------------------------- | ----------------------------- | --------------------------------------------------- |
| `did:key`               | Yes (zero lookup)              | No                        | N/A                           | Device keys, ephemeral peers, capability subjects   |
| `did:plc`               | Cached log verification        | Yes (signed op log)       | N/A                           | Long-lived portable user/space identities           |
| VC 2.0 + SD-JWT         | Yes (issuer key + status list) | Issuer-managed            | Yes (per-claim salted hashes) | External attestations (org role, moderation badges) |
| Object Capability Token | Yes (signature chain)          | Via delegation/revocation | Attenuated scope              | Fine-grained resource authorization inside ID       |

## 4. Design Takeaways for ID

1. **Keep internal authorization capability-first**: Use self-certifying `did:key`-style public keys and attenuated capability tokens for all intra-space permissions so everyday operations never depend on external DID resolvers.
2. **Use signed operation logs for portable long-lived identities**: Where users need durable cross-device identity with key recovery and rotation, model the identity root on an append-only signed operation log (`did:plc`-style) rather than mutable server rows.
3. **Accept SD-JWT / VC 2.0 only at policy boundaries**: Treat external verifiable credentials as inputs that mint scoped local capabilities (for example, granting a space-join capability after verifying an org-membership claim), preserving minimal disclosure and offline verification.

## 5. References

1. [W3C Decentralized Identifiers (DIDs) v1.0](https://www.w3.org/TR/did-core/)
2. [W3C Verifiable Credentials Data Model v2.0](https://www.w3.org/TR/vc-data-model-2.0/)
3. [IETF Selective Disclosure for JWTs (SD-JWT)](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-selective-disclosure-jwt)
4. [W3C CCG did:key Method Specification](https://w3c-ccg.github.io/did-key-spec/)
5. [did-method-plc Specification and Reference Repository](https://github.com/did-method-plc/did-method-plc)

- **Capabilities vs. identity**: Credentials prove _who_ a holder is or _what_ an issuer attested, whereas capabilities prove _authority to act_ on a specific resource without ambient identity checks.
  | Identifier / Proof | Offline Verification | Key Rotation | Selective Disclosure | Best Fit in ID |
  | --- | --- | --- | --- | --- |
  | `did:key` | Yes (zero lookup) | No | N/A | Device keys, ephemeral peers, capability subjects |
  | `did:plc` | Cached log verification | Yes (signed op log) | N/A | Long-lived portable user/space identities |
  | VC 2.0 + SD-JWT | Yes (issuer key + status list) | Issuer-managed | Yes (per-claim salted hashes) | External attestations (org role, moderation badges) |
  | Object Capability Token | Yes (signature chain) | Via delegation/revocation | Attenuated scope | Fine-grained resource authorization inside ID |

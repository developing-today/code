# Research Supplement: RFC 8080 -- Edwards-Curve Digital Security Algorithm (EdDSA) for DNSSEC

- **Batch / Track / Cells**: `21513-b465` / Track E (DNS, DNSSEC & DANE) / `E616-E618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: O. Sury and R. Edmonds, _Edwards-Curve Digital Security Algorithm (EdDSA) for DNSSEC_, RFC 8080, Proposed Standard (CURDLE WG), February 2017.
  - RFC Editor: <https://www.rfc-editor.org/info/rfc8080/>
  - DOI: <https://doi.org/10.17487/RFC8080>
  - Implementation reference: <https://doc.powerdns.com/authoritative/dnssec/profile.html>

## 1. Purpose and Algorithm Registration

RFC 8080 specifies how to encode Edwards-Curve Digital Signature Algorithm (EdDSA, defined in RFC 8032) public keys and signatures in DNSSEC `DNSKEY`, `DS`, and `RRSIG` resource records. Compared to legacy RSA DNSSEC algorithms, EdDSA provides compact fixed-size keys and signatures, deterministic signing (no per-signature RNG nonce reuse hazard), and fast verification.

IANA DNSSEC algorithm numbers registered by RFC 8080:

| Algorithm Number | Mnemonic  | Curve / Primitive             | Public Key Size | Signature Size |
| ---------------- | --------- | ----------------------------- | --------------- | -------------- |
| `15`             | `ED25519` | Ed25519 (RFC 8032, PureEdDSA) | 32 octets       | 64 octets      |
| `16`             | `ED448`   | Ed448 (RFC 8032, PureEdDSA)   | 57 octets       | 114 octets     |

## 2. Resource Record Wire Encodings

- **`DNSKEY` Resource Records (Section 3)**:
  - An `ED25519` public key is a 32-octet value encoded directly into the `DNSKEY` Public Key field as a raw bit string (no ASN.1/DER wrapper).
  - An `ED448` public key is a 57-octet value encoded directly into the `DNSKEY` Public Key field as a raw bit string.
- **`RRSIG` Resource Records (Section 4)**:
  - Signatures are generated using PureEdDSA (`Ed25519` or `Ed448`, without pre-hashing) over the canonical DNSSEC wire-format data defined in RFC 4034.
  - Signatures are stored directly as 64-octet (`ED25519`) or 114-octet (`ED448`) raw bit strings in the `RRSIG` Signature field.
- **`DS` Resource Records (Section 5)**:
  - Use algorithm number `15` (`ED25519`) or `16` (`ED448`) matching the corresponding `DNSKEY`.

## 3. Security Considerations

- Inherits the cryptographic security properties and implementation guidance of RFC 8032 (EdDSA) and RFC 7748 (elliptic curves for security).
- **Strict key isolation (Section 8)**: A private key used for signing a DNSSEC zone **MUST NOT** be reused for any other purpose outside that zone, preventing cross-protocol or cross-application signature attacks.
- Deterministic EdDSA signing eliminates the catastrophic nonce-reuse private-key recovery class seen in ECDSA implementations with weak entropy sources.

## 4. Specification and Design Takeaways for Spec-Gen

- **Fixed-length wire validation**: Parsers for `DNSKEY` and `RRSIG` records carrying algorithm `15` or `16` should enforce exact byte lengths (32/64 for `ED25519`, 57/114 for `ED448`) and reject trailing bytes or DER-encoded blobs.
- **No pre-hash mode**: Spec-gen signers must invoke PureEdDSA (not `Ed25519ph` or `Ed448ph`) over the canonical RRset wire bytes.
- **Zone-scoped key lifecycles**: Key-management schemas should bind each EdDSA private key to a single DNS zone identifier to enforce RFC 8080 Section 8 isolation.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm algorithm numbers (`15`, `16`), key/signature octet lengths, and key-reuse prohibition against RFC 8080.
- Confirm additive-only scope under `doc/20261220234501_research_supplement-rfc8080-eddsa-for-dnssec/README.md`.

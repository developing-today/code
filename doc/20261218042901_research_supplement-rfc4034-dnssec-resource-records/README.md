# RFC 4034: Resource Records for the DNS Security Extensions (DNSSEC)

Refs #21513, #18437, #20785

## Primary Sources

- [RFC 4034: Resource Records for the DNS Security Extensions](https://www.rfc-editor.org/info/rfc4034)
- [RFC 9364: DNS Security Extensions (DNSSEC)](https://www.rfc-editor.org/info/rfc9364/)

## Role in the Core DNSSEC Triad

RFC 4034 (March 2005, Arends, Austein, Larson, Massey, Rose) is the second document of the core DNSSEC triad alongside RFC 4033 (overview and requirements) and RFC 4035 (protocol modifications). It defines the wire formats, presentation formats, and canonical ordering rules for the four core DNSSEC resource records: `DNSKEY`, `RRSIG`, `NSEC`, and `DS`.

## Core Resource Records

- **`DNSKEY` (Type 48)**:
  - Stores public keys used strictly for DNS infrastructure (MUST NOT store arbitrary certificates or non-DNS keys). Class-independent with no special TTL requirements.
  - **Flags**: reserved bits 0-6 and 8-14 MUST be `0` on creation and ignored on receipt; defined flag values are `0`, `256` (Zone Signing Key), and `257` (Key Signing Key / Secure Entry Point).
  - **Protocol field**: MUST be `3`; any other value renders the `DNSKEY` invalid during signature verification.
  - **Algorithm field**: represented as an unsigned decimal integer or algorithm mnemonic.
- **`RRSIG`**:
  - Carries a cryptographic signature over an RRset, including the unsigned decimal **Key Tag**, the **Signer's Name** domain name, and the Base64-encoded **Signature** (whitespace permitted in presentation format).
- **`NSEC`**:
  - Provides authenticated denial of existence by naming the **Next Domain Name** in canonical DNS name order together with **Type Bit Maps** indicating which RRset types exist at the owner name.
  - Type bitmaps are organized into 256-type window blocks (window block 0 bit 1 = type 1 `A`, bit 2 = type 2 `NS`; window block 1 bit 1 = type 257). Bits for pseudo-types MUST be clear and ignored on read; empty window blocks MUST be omitted; trailing zero octets MUST be omitted.
- **`DS` (Type 43)**:
  - Delegation Signer record stored in a parent zone to authenticate a child zone's `DNSKEY` by recording its **Key Tag**, **Algorithm**, and cryptographic **Digest**. Class-independent with no special TTL requirements.

## Canonical DNS Name Order (Section 6.1)

For deterministic signing and `NSEC` chain construction, owner names are ordered right-to-left by label, treating each label as an unsigned left-justified octet string where uppercase US-ASCII letters sort as lowercase and the absence of an octet sorts before a zero octet (`example` precedes `a.example`, which precedes `z.example`).

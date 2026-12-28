# RFC 9558: Use of GOST 2012 Signature Algorithms in DNSKEY and RRSIG Resource Records for DNSSEC

## Metadata

- **RFC**: 9558
- **Title**: Use of GOST 2012 Signature Algorithms in DNSKEY and RRSIG Resource Records for DNSSEC
- **Published**: April 2024
- **Status**: Informational (Independent Submission Stream -- not an IETF standard; no IETF or IRTF cryptographic analysis performed)
- **Authors**: B. Makarenko, V. Dolmatov (Ed.)
- **DOI**: `10.17487/RFC9558`
- **Source**: https://www.rfc-editor.org/info/rfc9558/

## 1. Scope and Cryptographic Primitives

RFC 9558 specifies how to use the Russian national cryptographic standards **GOST R 34.10-2012** (256-bit elliptic curve digital signature algorithm, RFC 7091) and **GOST R 34.11-2012** (256-bit cryptographic hash function, RFC 6986) within DNSSEC (RFC 4033, RFC 4034, RFC 4035).

- **Curve Parameter Set**: `id-tc26-gost-3410-2012-256-paramSetA` (parameter set A as defined in RFC 7836).
- **Fixed Sizes**: Public key is 512 bits (64 octets); signature is 512 bits (64 octets); DS digest is 256 bits (32 octets).

## 2. DNSKEY Resource Record (Section 2)

- **Algorithm Number**: `23`
- **Mnemonic**: `ECC-GOST12`
- **Zone Signing**: `Y` (permitted for zone signing)
- **Public Key Wire Format**: The public key point `Q = (x, y)` MUST be encoded as exactly **64 octets** (512 bits), consisting of the 32-octet little-endian representation of coordinate `x` followed immediately by the 32-octet little-endian representation of coordinate `y`.
- **X.509 Compatibility**: To convert the 64-octet DNSKEY public key into an X.509 `SubjectPublicKeyInfo` structure (RFC 9215 Section 4 / RFC 5280 Section 4.1), implementations prepend the fixed 30-octet ASN.1 DER prefix beginning with `0x30 0x5c` and ending with `0x03 0x41 0x00`, which encodes algorithm OID `1.2.643.7.1.1.1.1` and parameter set OID `1.2.643.7.1.2.1.1.1`.

## 3. RRSIG Resource Record (Section 3)

- **Digest Calculation**: Compute `hash = GOSTR3411-2012(data)` using the 256-bit variant of GOST R 34.11-2012 over the canonical RRset wire data defined in RFC 4034.
- **Signature Generation**: Compute the 512-bit (64-octet) signature over `hash` according to RFC 7091 using parameter set A.
- **Ephemeral Nonce Safety**: The sample ephemeral key `k` shown in Section 3.1 is for test-vector illustration only and MUST NOT be reused in production signing; every signature requires a fresh unpredictable ephemeral value.

## 4. Delegation Signer (DS) Resource Record (Section 4)

- **Digest Type**: `5`
- **Algorithm Name**: `GOST R 34.11-2012`
- **Implementation Status**: `OPTIONAL`
- **Digest Wire Format**: Exactly **32 octets** (256 bits) produced by GOST R 34.11-2012 (RFC 6986) over the owner name and DNSKEY RDATA as specified in RFC 4034.

## 5. Operational, Deployment, and Security Considerations (Sections 5, 6, 8)

- **Optional Validator Support**: Support for `ECC-GOST12` and DS digest type `5` is `OPTIONAL`. Validators that do not implement these algorithms MUST ignore the unrecognized DNSKEY, RRSIG, and DS resource records in accordance with RFC 6840 Section 5.2.
- **Dual-KSK Transition**: Zone operators migrating to or deploying `ECC-GOST12` SHOULD maintain dual-KSK signing alongside a widely supported DNSSEC algorithm so that non-supporting validating resolvers do not treat the zone as insecure/unsigned.
- **Algorithm Rollover**: Operators SHOULD follow the DNSSEC timing and rollover procedures in RFC 7583.

## 6. IANA Considerations (Section 7)

IANA registered the following values:

| Registry                                         | Value | Name / Mnemonic     | Status / Zone Signing |
| :----------------------------------------------- | :---- | :------------------ | :-------------------- |
| DNS Security Algorithm Numbers                   | `23`  | `ECC-GOST12`        | Zone Signing: `Y`     |
| Delegation Signer (DS) RR Type Digest Algorithms | `5`   | `GOST R 34.11-2012` | `OPTIONAL`            |

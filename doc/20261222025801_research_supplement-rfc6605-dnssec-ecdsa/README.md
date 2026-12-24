# Research Supplement: RFC 6605 - ECDSA for DNSSEC

- **Batch / Track**: `21513-b519` / Track E (`E688-E690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: P. Hoffman and W. C. A. Wijngaards, "Elliptic Curve Digital Signature Algorithm (DSA) for DNSSEC", RFC 6605 (Proposed Standard), April 2012, https://www.rfc-editor.org/rfc/rfc6605

## 1. Registered Algorithm Numbers

RFC 6605 assigns two elliptic-curve signature algorithms in the IANA DNS Security Algorithm Numbers registry:

| Value | Mnemonic          | Curve / Hash         | Public Key Size | Signature Size |
| ----- | ----------------- | -------------------- | --------------- | -------------- |
| `13`  | `ECDSAP256SHA256` | NIST P-256 / SHA-256 | 64 octets       | 64 octets      |
| `14`  | `ECDSAP384SHA384` | NIST P-384 / SHA-384 | 96 octets       | 96 octets      |

Validators implementing Algorithm 13 or Algorithm 14 MUST also support NSEC3 (RFC 5155); no separate NSEC3-specific algorithm numbers are required.

## 2. Wire Format

- **`DNSKEY` Public Key RDATA**: Encodes the uncompressed affine point coordinates `Q = (x, y)` as the raw concatenation `x | y` (two fixed-width big-endian unsigned integers: 32 octets each for P-256, 48 octets each for P-384). Unlike X.509/TLS, the leading `0x04` uncompressed-point indicator byte is omitted.
- **`RRSIG` Signature RDATA**: Encodes the ECDSA signature `(r, s)` as the raw concatenation `r | s` of two fixed-width big-endian unsigned integers (32 octets each for P-256, 48 octets each for P-384), without ASN.1 DER framing.

## 3. Operational Advantages and Current Standing

- **Compact Packet Sizes**: Compared to 2048-bit `RSASHA256` (256-octet signatures), `ECDSAP256SHA256` reduces `DNSKEY` and `RRSIG` wire sizes by roughly 4x, keeping signed DNS responses comfortably below common 1232-byte EDNS0 UDP payload limits and lowering amplification factors.
- **RFC 8624 Standing**: `ECDSAP256SHA256` (Algorithm 13) is designated `MUST` for both signing and validation, making it the primary recommended algorithm for new DNSSEC zone deployments. `ECDSAP384SHA384` (Algorithm 14) is `MAY` for signing and `RECOMMENDED` for validation.

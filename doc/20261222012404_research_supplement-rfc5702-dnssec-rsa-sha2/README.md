# Research Supplement: RFC 5702 - Use of SHA-2 Algorithms with RSA in DNSSEC

- **Batch / Track**: `21513-b516` / Track E (`E685-E687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: J. Jansen, "Use of SHA-2 Algorithms with RSA in DNSKEY and RRSIG Resource Records for DNSSEC", RFC 5702 (Proposed Standard), October 2009, https://www.rfc-editor.org/rfc/rfc5702

## 1. Registered Algorithm Numbers

RFC 5702 introduces two DNSSEC cryptographic algorithms in the IANA DNS Security Algorithm Numbers registry to replace SHA-1-based RSA (`RSASHA1` / Algorithm 5 and `RSASHA1-NSEC3-SHA1` / Algorithm 7):

| Value | Mnemonic    | Hash Function | NSEC / NSEC3 Support |
| ----- | ----------- | ------------- | -------------------- |
| `8`   | `RSASHA256` | SHA-256       | Both NSEC and NSEC3  |
| `10`  | `RSASHA512` | SHA-512       | Both NSEC and NSEC3  |

Unlike SHA-1, no separate NSEC3-specific algorithm numbers are required: validators implementing Algorithm 8 or Algorithm 10 MUST also support NSEC3 (RFC 5155).

## 2. Wire Format for `DNSKEY` and `RRSIG`

- **`DNSKEY` Public Key RDATA**: Uses the RFC 3110 RSA public key encoding (1-octet exponent length if `< 256`, or a leading `0x00` followed by a 2-octet length, then the big-endian public exponent `e` and modulus `n`). RFC 5702 permits RSA modulus sizes from 512 to 4096 bits for `RSASHA256` and 1024 to 4096 bits for `RSASHA512`.
- **`RRSIG` Signature RDATA**: Computed using RSASSA-PKCS1-v1_5 (RFC 3447 / RFC 8017) with the standard DER `DigestInfo` prefix for SHA-256 (Algorithm 8) or SHA-512 (Algorithm 10) over the canonicalized RRSIG RDATA (excluding the signature field) concatenated with the canonicalized RRset.

## 3. Modern Operational Guidance (RFC 8624 Context)

- **Algorithm 8 (`RSASHA256`)**: Remains `MUST` for DNSSEC validation and `MUST` for signing support in RFC 8624, serving as the most widely deployed RSA algorithm across the root zone and TLDs (typically with 2048-bit KSKs and 1024- or 2048-bit ZSKs, though 2048-bit minimum is standard for new deployments).
- **Algorithm 10 (`RSASHA512`)**: Marked `NOT RECOMMENDED` for signing in RFC 8624 because RSA key strength is bounded by the modulus size rather than SHA-256 vs. SHA-512 hash length, while ECDSA P-256 (`Algorithm 13`) and Ed25519 (`Algorithm 15`) provide smaller signatures and faster signing.

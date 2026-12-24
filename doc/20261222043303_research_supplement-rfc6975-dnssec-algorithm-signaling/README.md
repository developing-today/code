# Research Supplement: RFC 6975 -- Signaling Cryptographic Algorithm Understanding in DNSSEC

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track E (`E694-E696`)
- **Batch**: `21513-b523` (`offset-producer-seat`)
- **Canonical Sources**:
  - RFC 6975 (Signaling Cryptographic Algorithm Understanding in DNSSEC): https://www.rfc-editor.org/rfc/rfc6975
  - IANA DNS EDNS0 Option Codes (`DAU`, `DHU`, `N3U`): https://www.iana.org/assignments/dns-parameters/dns-parameters.xhtml#dns-parameters-11

## Overview

RFC 6975 defines three **EDNS0 (RFC 6891) options** -- **DAU** (DNSSEC Algorithm Understood, option code 5), **DHU** (DS Hash Understood, option code 6), and **N3U** (NSEC3 Hash Understood, option code 7) -- enabling validating recursive resolvers to passively advertise which DNSSEC signing algorithms, DS digest algorithms, and NSEC3 hash algorithms they implement when querying authoritative servers.

## Option Structure and Signaling Semantics

1. **DAU (Option Code 5)**: Carries a variable-length list of 1-octet IANA DNSSEC Security Algorithm numbers (for example, `8` for RSASHA256, `13` for ECDSAP256SHA256, `15` for ED25519) supported by the validating resolver.
2. **DHU (Option Code 6)**: Carries a list of 1-octet IANA Delegation Signer (DS) Digest Type numbers (for example, `2` for SHA-256, `4` for SHA-384).
3. **N3U (Option Code 7)**: Carries a list of 1-octet IANA DNSSEC NSEC3 Hash Algorithm numbers (currently `1` for SHA-1).
4. **Query-Only, Advisory Semantics**: Resolvers include these options only in queries with the `DO` (DNSSEC OK) bit set; authoritative servers MUST NOT echo DAU/DHU/N3U in responses and MUST NOT alter DNSSEC signing behavior per query based on them. The options exist solely for **passive ecosystem measurement** prior to zone algorithm rollovers (such as migrating from RSA to ECDSA or Ed25519).

## Operational Notes

- **Rollover Telemetry**: Root and TLD operators aggregate DAU/DHU/N3U distributions across incoming queries to gauge global resolver readiness before deprecating legacy algorithms (such as SHA-1/RSASHA1) or adopting newer suites.
- **Privacy and Fingerprinting**: Because DAU/DHU/N3U lists can fingerprint specific resolver software versions, RFC 6975 makes emission optional and configurable (`send-report-channel` / EDNS signaling toggles in BIND, Unbound, and Knot Resolver).

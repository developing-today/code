# Research Supplement: RFC 4470 -- Minimally Covering NSEC Records and DNSSEC On-line Signing

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track E (`E691-E693`)
- **Batch**: `21513-b521` (`offset-producer-seat`)
- **Canonical Sources**:
  - RFC 4470 (Minimally Covering NSEC Records and DNSSEC On-line Signing): https://www.rfc-editor.org/rfc/rfc4470
  - RFC 4035 (Protocol Modifications for the DNS Security Extensions): https://www.rfc-editor.org/rfc/rfc4035

## Overview

RFC 4470 describes **DNSSEC white lies** -- an on-line signing technique that synthesizes **minimally covering NSEC records** on the fly for `NXDOMAIN` and `NODATA` responses. Because standard pre-signed NSEC chains (RFC 4034 / RFC 4035) link every existing owner name to the next existing owner name in canonical order, an attacker can walk the zone (`zone enumeration`). RFC 4470 eliminates zone walking without requiring NSEC3 (RFC 5155) by narrowing each synthesized NSEC span to cover only the queried non-existent name (or the exact owner name for `NODATA`).

## On-Line Synthesis Mechanics

1. **Canonical Ordering Bounds**: For a queried name `Q` that does not exist (and has no matching wildcard), the authoritative server computes an immediate canonical predecessor `P` (typically by prepending a minimal label or decrementing the leading octet/label) and an immediate canonical successor `S` (such as `\000.<Q>`) such that `P < Q < S` in RFC 4034 Section 6.1 canonical DNS name order.
2. **Type Bit Map**: The synthesized NSEC record lists `NSEC` and `RRSIG` in its type bit map (or, for `NODATA` on an existing name, the actual RR types present at that name) and is signed immediately with the zone's online Zone Signing Key (ZSK).
3. **Wildcard Proof**: To satisfy RFC 4035 Section 3.1.3.2 `NXDOMAIN` validation, the server also emits a second minimally covering NSEC proving that no wildcard exists at the closest encloser (`*.<closest-encloser>`).

## Operational Trade-Offs

- **Online Key Exposure & CPU Cost**: Because NSEC/RRSIG pairs are computed per unique negative query, the authoritative server must hold the private ZSK online and absorb signing CPU overhead, making it more sensitive to random-subdomain (water-torture) DoS unless rate-limited or paired with fast ECDSA/EdDSA keys.
- **Resolver Caching Efficiency**: Unlike pre-signed NSEC ranges (which enable RFC 8198 aggressive negative caching across wide lexicographic gaps), minimally covering NSEC records cover only a single query name, reducing cache reuse for distinct non-existent queries.

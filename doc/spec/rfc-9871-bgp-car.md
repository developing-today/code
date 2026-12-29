# RFC 9871: BGP Color-Aware Routing (CAR)

- **Status:** Experimental (November 2025)
- **Authors:** D. Rao (Ed., Cisco), S. Agrawal (Ed., Cisco)
- **Working Group / Area:** IETF IDR WG, Routing Area (RTG)
- **DOI:** `10.17487/RFC9871`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9871/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track B, B946-B948)

## 1. Purpose and Data Model (Sections 1-2.1)

RFC 9871 defines **BGP Color-Aware Routing (BGP CAR)**, a BGP-based framework
for establishing end-to-end intent-aware transport paths across multi-domain
networks (multiple IGP domains, multiple BGP ASes, and provider/customer
boundaries). Each _Color_ is a non-zero 32-bit integer representing a routing
intent (RFC 9256 Section 2.1), such as low delay, resource avoidance, or a 5G
slice.

- **New BGP SAFIs (AFI 1 IPv4 Unicast and AFI 2 IPv6 Unicast):**
  - **SAFI `83`:** BGP CAR SAFI (transport/underlay and CE-PE VRF routes).
  - **SAFI `84`:** BGP VPN CAR SAFI (adds an 8-octet RFC 4364 Route
    Distinguisher to keep overlapping customer CAR address spaces separate).
- **Capabilities:** Speakers MUST negotiate Multiprotocol BGP capability code 1
  (RFC 4760) for AFI 1/2 with SAFI `83` and/or `84`.

## 2. Extensible NLRI and Non-Key TLV Encoding (Sections 2.9, 9.1, 10)

Every CAR NLRI carries explicit `NLRI Length` (1 octet), `Key Length` (1 octet;
MUST be at least 2 less than `NLRI Length`), `NLRI Type` (1 octet), type-specific
key fields, and optional non-key TLVs (omitted in `MP_UNREACH_NLRI`). Explicit
key length enables Route Reflectors to propagate unknown NLRI types opaquely
and supports minimally disruptive RFC 7606 error handling.

### 2.1 BGP CAR NLRI Types Registry (Section 10.2, Specification Required)

| Type | Name                       | Key Fields (SAFI 83 / SAFI 84 adds 8-octet RD)                   | Primary Use Case                                                                      |
| ---- | -------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `0`  | Reserved                   | -                                                                | Reserved                                                                              |
| `1`  | Color-Aware Route `(E, C)` | `Prefix Length` (1B) + `IP Prefix` (var) + `Color` (4B non-zero) | Common loopback/endpoint `E` across multiple intents (MPLS, SR-MPLS, non-routed SRv6) |
| `2`  | IP Prefix `(E)`            | `Prefix Length` (1B) + `IP Prefix` (var)                         | Per-intent routable IP prefix (e.g., SRv6 intent locators) or best-effort transport   |

### 2.2 BGP CAR NLRI Non-Key TLV Types (Sections 2.9.2, 10.3)

Each Non-Key TLV header has a 1-octet `Type` (`R` reserved bit=0, `T` transitive
bit for next-hop-changing speakers, 6-bit type code) and 1-octet `Length`:

| Type Code | Name          | `T` Bit              | Length / Value                                         | Notes                                                                           |
| --------- | ------------- | -------------------- | ------------------------------------------------------ | ------------------------------------------------------------------------------- |
| `0`       | Reserved      | -                    | -                                                      | Reserved                                                                        |
| `1`       | `Label`       | `0` (non-transitive) | Multiple of 3 octets                                   | Single MPLS label or label stack (RFC 8277); swapped on next-hop-self           |
| `2`       | `Label-Index` | `1` (transitive)     | `7` octets (`1B Reserved + 2B Flags + 4B Label Index`) | SR-MPLS SID hint (RFC 8669); MUST NOT be sent in Prefix-SID attr for CAR        |
| `3`       | `SRv6 SID`    | `0` (non-transitive) | `<= 16` (transposed) or multiple of 16 octets          | 128-bit SRv6 SID(s) or RFC 9252 transposed portion; paired with Prefix-SID attr |

Placing per-prefix labels, label indexes, and SRv6 SIDs in Non-Key TLVs
preserves BGP UPDATE packing (Appendix D: up to 88% reduction for SR-MPLS
Label-Index vs. Prefix-SID attribute encoding).

## 3. Resolution, AIGP, Multi-Domain Color Mapping, and Steering (Sections 2.4-2.10, 3, 7-8)

- **Local Color Mapping Extended Community (`LCM-EC`, Section 2.9.5, 10.5):**
  Transitive Opaque Extended Community (`Type=0x3`, `Sub-Type=0x1b`, 2B
  Reserved=0, 4B non-zero `Color`). Used when CAR routes cross color-domain
  boundaries with incongruent color-to-intent mappings (preserving the end-to-end
  `(E, C)` NLRI unchanged) or to associate a color with a Type-2 IP Prefix
  route. If multiple `LCM-EC` instances are received, disregard all except the
  numerically highest value.
- **Resolution precedence (Sections 2.5, 2.10):** Local policy > BGP `Color-EC`
  (RFC 9012, for N:M intra-domain resolution) > `LCM-EC` > NLRI Color. Default
  producer preference for `(N, C)`: IGP Flexible Algorithm (RFC 9350) > SR
  Policy (RFC 9256) > BGP CAR.
- **Service steering (Section 3):** Colored service routes `(V/v, Color-EC C)`
  automatically steer onto `(E2, C)` (or routed SRv6 Service SIDs resolve over
  Type-2 SRv6 locator routes). Applicable across SAFI 1, 4, 70 (EVPN), 128
  (L3VPN), PW, and FlowSpec.
- **AIGP (Section 2.6):** Accumulates intent-specific metric (e.g., delay) with
  configurable discontinuity penalty when falling back to an alternate color or
  best-effort path.
- **Scaling & Convergence (Sections 2.7, 4-6):** Supports flat, hierarchical
  Next-Hop-Self (`H.NHS`), and hierarchical Next-Hop-Unchanged (`H.NHU`)
  designs, BGP `ADD-PATH` (RFC 7911), RT Constrain (RFC 4684), and Anycast SIDs
  so core BRs avoid `(Colors * PEs)` label-space exhaustion.

## 4. Error Handling and Security Considerations (Sections 2.11, 12)

- **RFC 7606 error handling:** Invalid `NLRI Length < 2` or `Key Length >
NLRI Length - 2` triggers `AFI/SAFI disable` (or `session reset` if CAR is
  the sole SAFI). TLV overrun or `< 2` remaining bytes MUST trigger
  `treat-as-withdraw`. Duplicate Non-Key TLV types discard all after the first.
- **Security:** Separate SAFI `83`/`84` isolates underlay transport prefixes
  from Internet/service routes. Protect BGP sessions with TCP-AO (RFC 5925),
  GTSM (RFC 5082), RPKI Origin Validation (RFC 6811), and strict boundary route
  filters; do not strip `LCM-EC`/`Color-EC` within cooperating domains.

## 5. Implementation Checklist

- [ ] Negotiate MP-BGP capability for AFI 1/2 with SAFI `83` (BGP CAR) and
      SAFI `84` (VPN CAR).
- [ ] Implement NLRI Type `1` `(E, C)` and Type `2` `(E)` encoding/decoding
      (with 8-octet RD for SAFI `84`) and omit Non-Key TLVs in `MP_UNREACH_NLRI`.
- [ ] Implement Non-Key TLVs `1` (`Label`, `T=0`), `2` (`Label-Index`, `T=1`),
      and `3` (`SRv6 SID`, `T=0`), plus `LCM-EC` (`Type=0x3, Sub-Type=0x1b`).
- [ ] Enforce resolution precedence (`Local Policy > Color-EC > LCM-EC > NLRI
Color`) and RFC 7606 error handling (`treat-as-withdraw` / `AFI/SAFI disable`).

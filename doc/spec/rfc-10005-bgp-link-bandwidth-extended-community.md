# RFC 10005: BGP Link Bandwidth Extended Community

## Metadata

- **RFC:** 10005
- **Title:** BGP Link Bandwidth Extended Community
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Inter-Domain Routing (IDR) WG / Routing Area (RTG)
- **Published:** June 2026
- **DOI:** 10.17487/RFC10005
- **Authors:** P. Mohapatra (Google LLC), R. Das, Ed. (HPE), S. Mohanty, Ed. (Zscaler), S. Krier (Cisco), R.J. Szarecki (Google LLC), A. Gattani (Arista Networks)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10005/

## 1. Scope and Wire Format (Sections 1-2)

RFC 10005 standardizes the **Link Bandwidth Extended Community** (RFC 4360) for BGP-4 (RFC 4271), enabling unequal-cost weighted load-balancing across BGP multipath next hops by advertising link or aggregate next-hop capacity.

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|Type=0x00/0x40 | SubType=0x04  |     Global Administrator      |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                      Local Administrator                      |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

| Field                  | Length   | Encoding and Semantics                                                                                                                                     |
| ---------------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Type`                 | 1 octet  | `0x00` (Transitive Two-Octet AS-Specific) or `0x40` (Non-Transitive Two-Octet AS-Specific)                                                                 |
| `SubType`              | 1 octet  | MUST be `0x04` (`Link Bandwidth`)                                                                                                                          |
| `Global Administrator` | 2 octets | SHOULD be the originating 2-octet ASN (`AS_TRANS` per RFC 6793 for 4-octet ASNs), or MAY be any operator-assigned 2-octet value; does not affect semantics |
| `Local Administrator`  | 4 octets | Bandwidth in **bytes per second** (not bits per second), encoded as IEEE 754-2019 32-bit single-precision floating point                                   |

Full 4-octet ASN encoding is intentionally not supported in this extended community format.

## 2. Protocol Procedures (Section 3)

### 2.1 Origination / Sender (Section 3.1)

- Senders SHOULD support originating both transitive (`0x00`) and non-transitive (`0x40`) variants and expose policy controls (and default transitivity visibility) for transitivity, Global Administrator, and bandwidth value.
- A zero bandwidth value (`0.0`) MAY be advertised (for example, to drain traffic during maintenance).
- Normally a single Link Bandwidth Extended Community is attached; during transition between legacy and upgraded speakers, a sender MAY attach one transitive and one non-transitive community with identical bandwidth values.
- Attachment/updates MAY occur on `Adj-RIB-In` or `Adj-RIB-Out`; implementations MAY allow sending non-transitive variants over eBGP via configuration.

### 2.2 Reception / Receiver (Section 3.2)

- Receivers **MUST** support processing both transitive (`0x00`) and non-transitive (`0x40`) variants and **MUST NOT** flap the session or treat a route as malformed based on transitivity or iBGP vs. eBGP session type.
- Zero bandwidth values are valid. When all contributing paths carry non-zero values, ratios drive weighted load-balancing; mixed zero/non-zero or all-zero path sets follow local policy (e.g., excluding zero-weight paths or falling back to ECMP).
- Link bandwidth **SHOULD NOT** be used as an input to BGP best-path selection. Transitivity does not affect weight calculation or FIB programming when bandwidth values match.

### 2.3 Re-Advertisement (Section 3.3)

- **Next Hop Changed (Sec 3.3.1):** Default behavior MAY be to remove, preserve unchanged, or regenerate the community; implementations SHOULD allow per-session override and expose their default.
- **Next Hop Unchanged (Sec 3.3.2):** Route reflectors and speakers preserving next hop **SHOULD NOT** alter the Link Bandwidth Extended Community.
- **Multipath Arithmetic (Sec 3.4):** Aggregate re-advertised bandwidth across constituent Local-RIB multipath entries MAY be computed per deployment policy (see `draft-ietf-bess-ebgp-dmz`).

## 3. Error Handling (Section 4)

- **Multiple Communities on One Route:** Receivers SHOULD select the community with the **lowest bandwidth value** (including zero), ignoring transitivity, unless overridden by local configuration.
- **Negative Values:** Senders SHOULD NOT originate negative bandwidth values; receivers **SHALL ignore** any Link Bandwidth Extended Community containing a negative floating-point value.
- **Zero Values:** MUST NOT be treated as malformed.
- **Missing Values:** If any contributing multipath lacks a valid Link Bandwidth Extended Community, equal-cost load-balancing (ECMP) SHOULD be used unless overridden by local policy.

## 4. IANA, Security, and Operational Considerations (Sections 5-7)

- **IANA (Sec 5):** Updates Sub-Type `0x04` to `Link Bandwidth` referencing RFC 10005 in both the Transitive (`0x00`) and Non-Transitive (`0x40`) Two-Octet AS-Specific Extended Community Sub-Types registries.
- **Security (Sec 6):** Capacity data reveals internal network topology and resource provisioning; operators SHOULD filter out Link Bandwidth Extended Communities at administrative domain boundaries toward untrusted peers.
- **Operational Transition (Sec 7):** Legacy implementations (prior to `draft-ietf-idr-link-bandwidth-09`) understood only the non-transitive variant; mixed deployments carrying both variants risk divergence if an older speaker updates only one. Mitigate by filtering/stripping the unsupported variant until all speakers (not merely Route Reflectors) are upgraded. Limit rapid bandwidth-value churn to preserve BGP stability.

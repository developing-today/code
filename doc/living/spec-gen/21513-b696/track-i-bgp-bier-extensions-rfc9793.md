# RFC 9793: BGP Extensions for Bit Index Explicit Replication (BIER)

- **Track / Cells:** Track I (`I919-I921`), Batch `21513-b696`
- **Primary Source:** [RFC 9793](https://www.rfc-editor.org/info/rfc9793/) (X. Xu, M. Chen, K. Patel, IJ. Wijnands, T. Przygienda, Z. Zhang, Ed.; IETF BIER WG; June 2025; Proposed Standard)
- **Refs:** `#21513`, `#18437`, `#20785`

## 1. Architecture and Scope (Sections 1-3)

RFC 9793 defines a new optional, transitive BGP path attribute -- the **BIER attribute** (Type Code `41`) -- to distribute Bit Index Explicit Replication (RFC 8279) state across a single Administrative Domain (AD) without requiring per-tree multicast signaling.

- **Applicable NLRIs:** Host routes (`/32` for IPv4, `/128` for IPv6) under `AFI 1` or `2` and `SAFI 1`, `2`, or `4`. When carrying the BIER attribute, the NLRI is the **BFR-prefix** (recommended loopback address).
- **TLV Framing:** 2-octet `Type`, 2-octet `Length` (octets of Value, no 4-octet padding), variable `Value`. All TLVs and nested sub-TLVs share a single 2-octet Type space (`BGP BIER TLV and Sub-TLV Types`).
- **Unknown TLVs:** Unknown or unsupported TLV/sub-TLV types MUST be preserved and propagated without marking the NLRI or BIER attribute malformed.

## 2. BIER TLV and Sub-TLVs (Sections 3.1-3.3, 8)

| Type      | Name                           | Fixed Value Layout                                           | Key Validation Rules                                                                                                                                                                                                                                               |
| :-------- | :----------------------------- | :----------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`       | Reserved                       | N/A                                                          | Reserved by RFC 9793                                                                                                                                                                                                                                               |
| `1`       | BIER TLV                       | `Sub-domain` (1B), `BFR-ID` (2B), `Reserved` (1B) + sub-TLVs | One per sub-domain; duplicate `Sub-domain` causes entire BIER attribute to be ignored                                                                                                                                                                              |
| `2`       | MPLS Encapsulation sub-TLV     | `Max SI` (1B), `BS Len` (4b), `Label` (20b) + sub-TLVs       | Label range `[Label, Label + Max SI]`; overflow > 20 bits ignores sub-TLV; repeated `BS Len` in same BIER TLV ignores all MPLS sub-TLVs in that TLV; overlapping ranges across BFR ignore all MPLS sub-TLVs from that BFR                                          |
| `3`       | non-MPLS Encapsulation sub-TLV | `Max SI` (1B), `BS Len` (4b), `BIFT-id` (20b) + sub-TLVs     | BIFT-id range `[BIFT-id, BIFT-id + Max SI]`; overflow > 20 bits ignores sub-TLV; repeated `BS Len` in same BIER TLV ignores entire BIER TLV; overlapping ranges across BFR ignore all non-MPLS sub-TLVs from that BFR (overlap with MPLS Label range is permitted) |
| `4`       | BIER Nexthop sub-TLV           | `Nexthop` (4B IPv4 or 16B IPv6)                              | At most one per top-level BIER TLV or per MPLS/non-MPLS Encapsulation sub-TLV                                                                                                                                                                                      |
| `5-65535` | Unassigned                     | N/A                                                          | First Come First Served (RFC 8126)                                                                                                                                                                                                                                 |

## 3. Validation, Propagation, and Partial BSL Support (Section 4)

- **Syntactic Check:** Total length of top-level BIER TLVs (including Type+Length headers) MUST equal the BIER path attribute length, and total length of child sub-TLVs MUST equal their parent TLV Length. Failure triggers RFC 7606 **attribute discard** for the BIER attribute.
- **Semantic Check:** Enforce Section 3 rules (duplicate sub-domain, 20-bit range overflow, duplicate BSL, overlapping label/BIFT-id ranges). Duplicate non-zero `BFR-ID` across distinct BFR-prefixes in the same sub-domain excludes both prefixes from BIFT calculation and logs an error.
- **Re-Advertisement by BFR:** When a BFR updates the top-level `BIER Nexthop` sub-TLV to its own BFR-prefix, it MUST replace the supported MPLS/non-MPLS Encapsulation sub-TLVs with its own. If it does not update `BIER Nexthop`, it MUST NOT update the Encapsulation sub-TLVs.
- **Partial BSL Support:** For supported BSLs, strip any nested `BIER Nexthop` sub-TLV from the Encapsulation sub-TLV (inheriting the updated top-level Nexthop). For unsupported BSLs:
  1. Preserve any existing nested `BIER Nexthop` sub-TLV unchanged;
  2. Otherwise copy the original pre-update top-level `BIER Nexthop` into the Encapsulation sub-TLV;
  3. Otherwise insert a nested `BIER Nexthop` set to the original `BFR-prefix`;
  4. Recompute all parent TLV `Length` fields.

## 4. BIFT Calculation and Tunneling (Sections 5-6)

- For each non-zero `BFR-ID` in a sub-domain, `BFR-NBR` resolves with strict precedence:
  1. Nested `BIER Nexthop` inside the matching Encapsulation sub-TLV;
  2. Top-level `BIER Nexthop` inside the BIER TLV;
  3. The `BFR-prefix` NLRI itself.
- If `BFR-NBR` is not directly connected (e.g., separated by a non-BFR BGP speaker that transparently propagated the optional transitive attribute), BIER packets are tunneled (MPLS LSP, IP/GRE, etc.) to `BFR-NBR`.

## 5. Administrative Domain Boundary Guard (Section 7)

- Boundary routers MUST implement an EBGP session/group policy controlling whether the BIER attribute is permitted; the default MUST be **NOT allowed**.
- When disallowed:
  - Outbound: MUST NOT transmit the BIER attribute to the EBGP peer.
  - Inbound: MUST treat a received BIER attribute as an unrecognized non-transitive attribute (quietly ignore and do not propagate).

## 6. Related Governance

- Fleet scheduler governance and Surface 9 OpenClaw trial / Surface 4 workflow inventory are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md).

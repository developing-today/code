# RFC 9812 Living Specification: Clarification of IPv6 Address Allocation Policy (BCP 242)

- **Batch / Track**: `21513-b701` / Track A (`A928-A930`)
- **Primary Source**: [RFC 9812](https://www.rfc-editor.org/info/rfc9812/) (BCP 242) -- _Clarification of IPv6 Address Allocation Policy_ (IETF Best Current Practice, October 2025; B. Carpenter, S. Krishnan, D. Farmer; 6MAN WG, INT Area; DOI `10.17487/RFC9812`)
- **Updates**: RFC 7249 (Internet Numbers Registries); clarifies RFC 1881 stream status
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Policy Change

RFC 9812 strengthens the IANA registration procedure for non-routine allocations out of the "Reserved by IETF" space (roughly 7/8ths of the IPv6 address space outside the 125-bit unicast block `2000::/3`) in the IANA _IPv6 Address Space_ registry.

1. **Upgrade from "IESG Approval" to "IETF Review"**: Previously, IANA listed "IESG Approval" (BCP 26 / RFC 8126 fallback mechanism, which does not strictly require an RFC). RFC 9812 replaces that policy with **IETF Review** (BCP 26), matching the sibling _IPv6 Global Unicast Address Space_ and _IPv6 Special-Purpose Address Space_ registries and reflecting actual practice (e.g., RFC 9602 moving `5f00::/16` for SRv6 SIDs).
2. **Why Not "Standards Action"**: Opening a new IPv6 address block does not always require a new protocol standard, so "IETF Review" provides full IETF consensus review without over-constraining operational allocations.
3. **RFC 1881 Stream Clarification**: Clarifies that RFC 1881 (joint IAB/IESG publication following IETF Last Call) belongs to the IETF Stream (RFC 8729), not "Legacy".

## 2. Normative Text Update to RFC 7249 Section 2.3

| Version            | RFC 7249 Section 2.3 First Paragraph                                                                                                                                                                  |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Prior (RFC 7249)   | "...expectation that further assignment of globally unique unicast address space will be made from this reserved space in accordance with future needs."                                              |
| Updated (RFC 9812) | "...expectation that further assignment of globally unique unicast address space will be made from this reserved space in accordance with future needs, through "IETF Review" as defined in [BCP26]." |

## 3. IANA, Security, and Platform Mapping

- **IANA Action**: Registration procedure for the _IPv6 Address Space_ registry updated to `IETF Review`.
- **Security**: Inherits RFC 7249 security considerations; disciplined, consensus-reviewed allocation mechanisms preserve operational address accountability and prevent premature hijacking or fragmentation of reserved prefixes.
- **Mapping to `developing-today/code`**: Reinforces address-space validation tables in `id-sync` and `fleet` networking: treat IANA-reserved IPv6 space outside `2000::/3` and explicitly allocated special-purpose blocks (such as `5f00::/16` or ULA `fc00::/7`) as non-routable unless backed by an IETF-reviewed registry update.

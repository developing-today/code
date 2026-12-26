# Track I Living Spec: BGP Classful Transport Planes (RFC 9832)

- Batch: `21513-b705`
- Cells: `I931`, `I932`, `I933`
- Primary Source: RFC 9832, *BGP Classful Transport Planes* (Experimental, September 2025, IETF IDR WG; K. Vairavakkalai, Ed., N. Venkataraman, Ed.; https://www.rfc-editor.org/info/rfc9832/)
- Related Standards: RFC 4364, RFC 4684 (RTC), RFC 4760, RFC 7606, RFC 7911 (ADD-PATH), RFC 8029 (MPLS OAM), RFC 8212, RFC 8277, RFC 9012, RFC 9252, RFC 9543, RFC 9830

## Scope & Core Architecture

RFC 9832 defines **Intent-Driven Service Mapping** across single-AS and multi-AS (Option A, B, and C) provider networks by introducing three constructs:

1. **Transport Class (TC)** -- groups underlay tunnels (RSVP-TE, SR-TE, IGP Flex-Algo, LDP, BGP CT) offering similar SLAs under a 32-bit **Transport Class ID** (interchangeable with Color; `0` reserved for Best-Effort Transport Class ID, `1-4294967295` Private Use), each backed by a **Transport Route Database (TRDB)** keyed by endpoint address (`EP`, ignoring RD).
2. **Resolution Scheme** -- maps a **Mapping Community** role (any BGP CCA such as `color:0:100` or `transport-target:0:100`) to an ordered list of TRDBs for longest-prefix-match (LPM) next-hop resolution with ordered fallback (defaulting to Best-Effort TRDB when no Mapping Community is present or no matching scheme exists).
3. **BGP Classful Transport (BGP CT) Family** -- new BGP **SAFI 76** (`Classful Transport`), negotiated via RFC 4760 Multiprotocol Extensions for IPv4 (`1/76`) and IPv6 (`2/76`), using RFC 8277 NLRI encoding (`8-byte RD + IPv4/IPv6 prefix` plus MPLS label, or Implicit NULL label `3` for non-MPLS/SRv6/UDP-only speakers).

## Wire Formats, IANA Code Points & Precedence

- **BGP SAFI**: `76` (`Classful Transport (CT)`), pairs `1/76` and `2/76`.
- **Transport Class Route Target Extended Community**: Transitive Type `0x0a` / Sub-Type `0x02` (`Route Target`), with 2-octet Reserved field (zero on TX, ignored/unaltered on RX) and 4-octet Transport Class ID (`transport-target:0:<TC>`). Non-Transitive Type `0x4a` / Sub-Type `0x02` is reserved; if both transitive and non-transitive versions appear on a route, only the transitive one is used.
- **Next Hop Lengths**: MUST be `4` (IPv4), `12` (VPN-IPv4 with 8B zero RD), `16`/`32` (IPv6 / IPv6+link-local), or `24`/`48` (VPN-IPv6 with 8B zero RD). Any other length is an error handled via BGP session reset per RFC 7606 Section 7.11.
- **Color / TC Precedence (most specific to least specific)**: (1) Color sub-TLV in Tunnel Encapsulation Attribute (RFC 9012), (2) Transport Class RT on a BGP CT route, (3) Color extended community on a BGP service route.
- **MPLS OAM Target FEC Stack Sub-TLVs** (RFC 8029): Sub-Type `31744` (IPv4 BGP CT, length `13`: 8B RD + 4B prefix + 1B length) and Sub-Type `31745` (IPv6 BGP CT, length `25`: 8B RD + 16B prefix + 1B length).

## Protocol, Scaling & Error-Handling Invariants

- **RTC & EBGP Filtering**: Speakers implementing RFC 4684 MUST apply RTC to Transport Class RTs (considering multiple EBGP RTC paths, not only best path); explicit EBGP import/export policies per RFC 8212 are recommended to prevent inter-AS transport route leakage.
- **SRv6 Interop**: When carrying SRv6 SIDs in BGP Prefix-SID (RFC 9252) on `2/76`, the SRv6 Transposition Scheme MUST be disabled so MPLS-only speakers do not misinterpret transposed SIDs as MPLS labels.
- **Error Handling**: Invalid Transport Class extended communities or malformed attributes on otherwise parseable BGP CT routes use RFC 7606 treat-as-withdraw, keeping diagnostic state as Unusable.
- **Path Diversity & Label Allocation**: Unique RDs per originator and BGP ADD-PATH (RFC 7911) prevent RR path hiding; per-prefix label allocation (`RD, EP` or `TC, EP`) localizes convergence churn at border nodes.

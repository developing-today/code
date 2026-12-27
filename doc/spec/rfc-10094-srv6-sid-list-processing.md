# RFC 10094: Clarifying Segment Routing over IPv6 (SRv6) Segment Identifier (SID) List Processing

- **Document:** RFC 10094 (Proposed Standard, November 2026; updates RFC 8754)
- **Authors:** A. Farrel (Old Dog Consulting), S. Krishnan (Cisco Systems)
- **Working Group / Area:** IPv6 Maintenance (6MAN) / Internet Area (INT)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10094/
- **DOI:** https://doi.org/10.17487/RFC10094
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10094 updates RFC 8754 (IPv6 Segment Routing Header, SRH) to clarify that entries in the SRH `Segment List` are 128-bit entries that are **mapped** to the IPv6 packet's 128-bit Destination Address -- they do NOT have to be raw, fully formed IPv6 addresses copied verbatim. The specification makes no changes to the SRv6 architecture (RFC 8402); it formalizes the mapping semantics already exercised by Compressed SRv6 SID encodings such as `REPLACE-CSID` in RFC 9800 and enables future encodings (for example, encrypted SID lists) without requiring repeated updates to RFC 8754.

## 2. Core Clarification (Section 2)

- The 128-bit IPv6 header `Destination Address` MUST still hold a routable IPv6 address for forwarding.
- Deriving that Destination Address from the next SRH `Segment List` entry may be either a **direct copy** (when the entry is a plain IPv6 address) or a **mapping function** (for example, expanding a compressed SID per RFC 9800).

## 3. Normative Updates to RFC 8754 (Section 3)

| RFC 8754 Section                     | Prior Wording / Behavior                                                                                                    | Updated Wording (RFC 10094)                                                                                                                                                         |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Sec 2 (`Segments Left`)              | Referenced RFC 8200 Sec 4.4 only                                                                                            | Incorporates Erratum 7102: specifically, the number of unprocessed 128-bit entries in the Segment List                                                                              |
| Sec 2 (`Segment List` figure & text) | Described `Segment List[0..n]` as `"128-bit IPv6 address(es)"`                                                              | Updated to `"128-bit entry mapped to IPv6 addresses"` / `"128-bit entries representing the nth segment"` (still ordered from last segment at index `0` to penultimate at `1`, etc.) |
| Sec 2.1.2.1 (HMAC verification)      | Checked `destination address == Segment List[Segments Left]`; HMAC input described as `"All addresses in the Segment List"` | Updated to `destination address == address created by mapping from Segment List[Segments Left]`; HMAC input updated to `"All entries in the Segment List (variable octets)"`        |
| Sec 5.4 (ICMP processing)            | `"The SID at Segment List[0] may be used as the destination address of the invoking packet."`                               | Updated to `"The SID at Segment List[0] may be mapped to derive the destination address of the invoking packet."`                                                                   |

## 4. Operational, Security, and IANA Considerations (Sections 4-6)

- **Operational visibility (Section 4):** Packet-inspection, telemetry, and troubleshooting tools that parse SRH `Segment List` entries MUST account for the fact that entries may be encoded/compressed rather than literal IPv6 addresses.
- **Security (Section 5):** Does not alter baseline SRv6 security properties (RFC 8402, RFC 8754), and clarifies that mapping semantics allow future confidentiality protections such as encrypting the SID list.
- **IANA Considerations (Section 6):** Requires **no IANA actions**.

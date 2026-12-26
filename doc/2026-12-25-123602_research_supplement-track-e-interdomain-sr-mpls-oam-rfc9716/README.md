# Inter-Domain SR-MPLS Ping and Traceroute Mechanisms Supplement (RFC 9716)

- **Batch**: 21513-b679 (Track E: E898-E900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9716, _Mechanisms for MPLS Ping and Traceroute Procedures in Inter-Domain Segment Routing Networks_ (February 2025, Proposed Standard, MPLS WG / RTG Area)
- **Authors**: S. Hegde, K. Arora, M. Srivastava, S. Ninan, N. Kumar
- **Source URL**: https://www.rfc-editor.org/info/rfc9716/
- **DOI**: https://doi.org/10.17487/RFC9716

## 1. Problem Statement and Fast-Path Reply Architecture (E898)

In inter-AS and inter-domain SR-MPLS networks, transit or egress responders frequently lack IP reachability back to the LSP ping/traceroute initiator or Path Monitoring System (PMS). Earlier workarounds required pre-provisioned GRE tunnels (RFC 8403) or slow-path echo relay chains (RFC 7743). RFC 9716 enables fast-path MPLS echo replies by combining Reply Mode `5` (_Reply via Specified Path_) with the Reply Path TLV (TLV 21, RFC 7110) populated with an ordered reverse Segment Routing segment list.

## 2. New IANA Sub-TLVs, Flags, and Return Codes (E899)

RFC 9716 defines three Segment sub-TLVs in the IANA registry "Sub-TLVs for TLV Types 1, 16, and 21":

| Sub-TLV Type | Name           | Length (octets) | Payload                                                 |
| ------------ | -------------- | --------------- | ------------------------------------------------------- |
| 46           | Type-A Segment | 8               | SID only (20-bit MPLS label + TC + S + TTL)             |
| 47           | Type-C Segment | 8 or 12         | IPv4 Node Address + SR Algorithm + optional 4-octet SID |
| 48           | Type-D Segment | 20 or 24        | IPv6 Node Address + SR Algorithm + optional 4-octet SID |

Additional IANA allocations:

- **Segment ID Sub-TLV Flags Registry**: Bit `1` is assigned as the **`A-Flag`**, indicating that an SR Algorithm (including Flex-Algo, RFC 9350) is present in Type-C or Type-D sub-TLVs (ignored in Type-A).
- **Reply Path Return Codes**:
  - `0x0006`: _Use Reply Path TLV from this echo reply for building the next echo request_.
  - `0x0007`: _Local policy does not allow dynamic return path building_.

## 3. Dynamic Return Path Construction and Security (E900)

When the head-end lacks a complete multi-domain Link-State Database (LSDB), traceroute builds the return path dynamically hop-by-hop across domain borders (Section 5.5):

1. **Area Border Routers (ABRs)** prepend their own Node-SID to the Reply Path TLV and, when neighboring domains use non-uniform SRGBs, translate incoming Type-C or Type-D sub-TLVs into Type-A MPLS label SIDs using the local SRGB.
2. **Ingress ASBRs** prepend `[Node-SID, reverse EPE-SID]` and return code `0x0006` so the initiator carries the updated reverse segment list into subsequent echo requests.
3. **Policy Opt-Out**: Border nodes that disallow dynamic construction return `0x0007`.

**Security Considerations**: Implementations must apply RFC 8029 origin filtering and rate-limiting/DoS protections for MPLS echo processing, and operators are recommended to deploy MACsec (IEEE 802.1AE) on inter-domain links to protect OAM traffic across administrative boundaries.

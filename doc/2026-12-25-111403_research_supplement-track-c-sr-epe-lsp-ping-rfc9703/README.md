# Research Supplement: RFC 9703 -- LSP Ping/Traceroute for SR EPE-SIDs (MPLS)

- **Track / Cells**: Track C (`C895-C897`)
- **Batch**: `21513-b676` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9703: Label Switched Path (LSP) Ping/Traceroute for Segment Routing (SR) Egress Peer Engineering (EPE) Segment Identifiers (SIDs) with MPLS Data Plane](https://www.rfc-editor.org/info/rfc9703/) (DOI: [10.17487/RFC9703](https://doi.org/10.17487/RFC9703))
- **Publication Metadata**: December 2024 | Proposed Standard | MPLS WG (RTG Area) | Authors: S. Hegde, M. Srivastava, K. Arora, S. Ninan, X. Xu

## 1. Executive Scope

RFC 9703 extends MPLS LSP Ping and Traceroute (RFC 8029, RFC 8287, RFC 8690) to validate control-plane vs. forwarding-plane synchronization for Segment Routing BGP Egress Peer Engineering (EPE) SIDs (RFC 9086, RFC 9087) across cooperating Autonomous Systems. Without EPE-specific Target FEC Stack definitions, a software defect on an ASBR that advertises a PeerAdj SID for link `C->D` while actually forwarding MPLS packets over link `C->E` can go completely undetected if `E` still has a valid path to the destination.

## 2. Target FEC Stack Sub-TLV Definitions (Sections 4 and 6)

IANA allocated three new sub-TLVs in the "Sub-TLVs for TLV Types 1, 16, and 21" registry (Target FEC Stack TLV Type 1, Reverse-Path Target FEC Stack TLV Type 16, and Reply Path TLV Type 21):

| Sub-Type | Sub-TLV Name     | Fixed / Variable Length                                          | Key Identification Fields                                                                                                                                 |
| -------- | ---------------- | ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **38**   | **PeerAdj SID**  | 28 octets (IPv4, `Adj type=1`) or 52 octets (IPv6, `Adj type=2`) | `Adj type`, Local/Remote 4-octet ASNs, Local/Remote BGP Router IDs, Local/Remote Interface Addresses (4 or 16 octets; `0` skips incoming interface check) |
| **39**   | **PeerNode SID** | 16 octets (base format, Fig. 2)                                  | Local/Remote 4-octet ASNs (Member-AS when BGP Confederations RFC 5065 apply), Local/Remote BGP Router IDs                                                 |
| **40**   | **PeerSet SID**  | Variable (by element count)                                      | Local ASN, Local BGP Router ID, 2-octet `No. of elements in set`, list of `(Remote ASN, Remote BGP Router ID)` pairs                                      |

Scope exclusions: unnumbered EBGP interfaces, link-local IPv6 addresses, anycast/multicast addresses, and non-cooperating external AS domains (where OAM packets are expected to be dropped). During AS migration (RFC 7705), carrying the global ASN instead of the "local AS" will cause FEC validation failures.

## 3. EPE-SID Data-Plane Validation Procedure (Section 5)

Appended to step 4a of RFC 8287 Section 7.4 when a remote ASBR receives an MPLS OAM packet with `Label-stack-depth == 0`:

1. **Length Check**: Malformed sub-TLV lengths MUST return **Return Code 1** ("Malformed echo request received", RFC 8029).
2. **BGP Identity & Session Check**: Default `Best-return-code` to **10** ("Mapping for this FEC is not the given label at stack-depth `<RSC>`"). Verify that the receiving node's BGP Local AS and Router ID match the Remote AS / Remote Router ID (or one of the set elements for Sub-Type 40), and that an active EBGP session exists with the advertised Local AS and Local Router ID.
3. **Incoming Interface Check (PeerAdj SID Sub-Type 38)**: If Remote Interface Address is non-zero, set `Best-return-code` to **35** ("Mapping for this FEC is not associated with the incoming interface", RFC 8287) and verify the OAM packet arrived on the exact matching interface.
4. **Success**: When all checks pass, return **Return Code 3** ("Replying router is an egress for the FEC at stack-depth `<RSC>`").

## 4. Security Considerations and Architecture Takeaways (Section 7)

- **Cross-AS Topology Leakage**: RFC 8287 does not force a traceroute initiator to prune popped FECs from the Target FEC Stack TLV after receiving a Target FEC Stack Change TLV. Initiators crossing AS boundaries via EPE-SIDs MUST strip previous-AS FECs on subsequent `TTL+1` probes to avoid leaking internal AS topology to downstream autonomous systems.
- **Multi-Hop Load Balancing**: For multi-hop EBGP PeerNode SIDs, controllers can correlate received DDMAP TLVs (RFC 8029) with BGP-LS state to audit ECMP egress links, though discrepancies between controller topology and router forwarding remain outside router-side OAM validation.

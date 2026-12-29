# RFC 9914: Root-Initiated Routing State in RPL (DAO Projection)

- **Status:** Proposed Standard (April 2026)
- **Category:** Standards Track (IETF ROLL Working Group, Routing Area)
- **Authors:** P. Thubert (Ed.), R.A. Jadhav, M. Richardson
- **DOI:** `10.17487/RFC9914`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9914/
- **Updates:** RFC 6550 (RPL), RFC 6553 (RPL Option), RFC 8138 (6LoRH)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9914 specifies **DAO Projection** for the Routing Protocol for Low-Power and Lossy Networks (RPL, RFC 6550). Standard Non-Storing Mode RPL routes all peer-to-peer (P2P) traffic up to the DODAG Root and back down via strict Source Routing Headers (SRHs), causing routing stretch, congestion near the Root, and oversized headers in deep networks.

RFC 9914 enables the RPL Root (acting for an internal or external PCE) to install **Projected Routes (P-Routes)** inside a Non-Storing Mode main DODAG -- either as **Storing Mode segments** (reducing SRH size via loose source routing) or as **Non-Storing Mode protection paths** combined into multi-path underlay **Tracks** (Local RPL Instances `128..191`, uniquely identified by `(DODAGID, TrackID)` with bit 1 = 0).

## 2. Protocol Extensions and Wire Formats (Sections 4--5 & 11)

| Registry / Structure        | Code / Bit                | Name                                                                                | Purpose                                                                                                                                            |
| --------------------------- | ------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| RPL Control Codes           | `0x09`                    | `P-DAO-REQ`                                                                         | Ingress node requests Track creation/refresh/teardown (`K`, `R` flags, `ReqLifetime`, `PDRSequence`)                                               |
| RPL Control Codes           | `0x0A`                    | `PDR-ACK`                                                                           | Root acknowledges Track lifecycle (`Track Lifetime`, `PDR-ACK Status` `E                                                                           | R   | Value`: `0`Unqualified Acceptance /`0`Unqualified Rejection /`1` Transient Failure) |
| RPL Control Message Options | `0x0F`                    | `SM-VIO`                                                                            | Storing Mode Via Information Option (strict hop-by-hop segment; `P-RouteID`, `Seg. Sequence`, `Seg. Lifetime`, compressed SRH-6LoRH Via Addresses) |
| RPL Control Message Options | `0x10`                    | `NSM-VIO`                                                                           | Non-Storing Mode Via Information Option (loose source-routed protection path installed at Track ingress; egress is implicit Target)                |
| RPL Control Message Options | `0x11`                    | `SIO`                                                                               | Sibling Information Option (`S` same-DODAG, `B` bidirectional symmetry, `Comp.`, `Opaque`, `Step in Rank`) advertised to Root for PCE topology     |
| DAO / DAO-ACK Flags         | Bit `2` / Bit `1`         | `P` (Projected)                                                                     | Distinguishes P-DAO and P-DAO-ACK from standard DAO/DAO-ACK                                                                                        |
| DODAG Config Option Flags   | Bit `0`                   | `D` (Projected Routes Support)                                                      | Signals Root accepts `P-DAO-REQ` for MOP 0..6 (implicit for MOP 7)                                                                                 |
| RPL Option Flags (RFC 6553) | Bit `3`                   | `P` (Projected-Route)                                                               | Signals Track forwarding in RPI (`O`, `R`, `F`, and `SenderRank` MUST be 0 when `P=1`)                                                             |
| 6LoRH Type (RFC 8138)       | `8` (Elective & Critical) | `P-RPI-6LoRH`                                                                       | Compresses RPI along P-Routes (Critical unless SRH-6LoRH controls routing)                                                                         |
| ICMPv6 Type 1 Code          | `9`                       | `Error in P-Route`                                                                  | Sent (throttled) to Root on P-Route drop/forwarding failure                                                                                        |
| RPL Rejection Status        | `2`, `3`, `4`, `5`        | `Out of Resources`, `Error in VIO`, `Predecessor Unreachable`, `Unreachable Target` | Negative P-DAO-ACK status codes                                                                                                                    |

## 3. Installation, Forwarding Precedence, and Loop Avoidance (Sections 3.2 & 6)

- **Storing Mode Segment Installation (Section 6.4.2):** Root sends P-DAO (`SM-VIO`) to segment egress; egress verifies Target reachability and propagates unchanged in reverse order (`egress -> ingress`), installing routes at each hop until ingress returns `P-DAO-ACK` to Root.
- **Non-Storing Mode Protection Path Installation (Section 6.4.3):** Root sends P-DAO (`NSM-VIO`) to Track ingress, which installs an IP-in-IP tunnel carrying the verbatim `SRH-6LoRH` chain, `P-RPI-6LoRH`, and `IP-in-IP 6LoRH`. Downstream segments MUST be installed before loose protection paths referencing them.
- **Teardown and Make-Before-Break Maintenance (Sections 6.5--6.6):** Lifetime `0` triggers No-Path P-DAO cleanup. Updating a segment section installs the new section from downstream to upstream before draining and removing the old section.
- **Strict Forwarding Precedence (Section 6.7):** (1) Self-delivery / SRH consumption, (2) direct neighbor, (3) indirect neighbor via multicast DAO/SIO, (4) segment RIB entry in same Track, (5) nested Track encapsulation. **Loop-Avoidance Rule:** A packet decapsulated from a Track MUST NOT fall back to the main DODAG default route; it MUST be dropped with throttled ICMPv6 Code `9` (`Error in P-Route`) to the Root.
- **TrackID Collision Avoidance (Section 6.3):** Track ingress allocates Local `RPLInstanceID` ascending from `0`; Root allocates descending from `63`.

## 4. Implementation Profiles and Security (Sections 8 & 10)

- **Profiles 0--9:** Profiles `0` (legacy Non-Storing RPL) and `1` (Storing Mode P-Route segments along main DODAG) are REQUIRED for LLN implementations; Profile `2` is RECOMMENDED in high-speed wired networks; Profiles `3--9` add Local Instance Tracks, SIO-based non-DODAG segments, loose source-routed Tracks, Storing Mode main DODAGs, and full-DODAG visibility for RAW PLRs.
- **Security:** Only the authenticated main Root (verified by matching main DODAGID and L2/join-protocol trust such as 6TiSCH CoJP, RFC 9031) MAY originate P-DAOs; receivers MUST silently ignore P-DAOs from non-Root sources and reject VIOs containing duplicate Via Addresses (`Error in VIO`).

## 5. Implementation Checklist for `developing-today/code`

1. Implement `P-DAO` / `P-DAO-ACK` (`P` flag), `P-DAO-REQ` (`0x09`), `PDR-ACK` (`0x0A`), `SM-VIO` (`0x0F`), `NSM-VIO` (`0x10`), and `SIO` (`0x11`), plus `P-RPI-6LoRH` (type `8`).
2. Enforce strict 5-step Track forwarding precedence and hard-drop packets exiting a Track whose destination is unreachable rather than falling back to the main DODAG.
3. Validate P-DAO origin against the main DODAGID, reject duplicate VIO hops with status `3` (`Error in VIO`), and emit throttled ICMPv6 Type 1 Code `9` on P-Route drops.

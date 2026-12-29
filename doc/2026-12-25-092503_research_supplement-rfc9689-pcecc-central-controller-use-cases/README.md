# Research Supplement: IETF RFC 9689 - Use Cases for a PCE as a Central Controller (PCECC)

- **Batch / Track / Cells**: `21513-b673` | Track H | `H889-H891`
- **Primary Source**: [IETF RFC 9689](https://www.rfc-editor.org/info/rfc9689/) (Informational, December 2024, DOI `10.17487/RFC9689`)
- **Authors / WG**: Z. Li, D. Dhody, Q. Zhao, Z. Ke, B. Khasanov; TEAS Working Group, Routing Area
- **Related Specifications**: RFC 8283 (PCECC Architecture), RFC 9050 (PCEP for PCECC), RFC 8664 (PCEP SR), RFC 9256 (SR Policy), RFC 9603 (PCEP SRv6), RFC 8253 (PCEPS TLS)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Hybrid SDN Control Model via PCEP

IETF RFC 9689 catalogs deployment use cases for operating a Path Computation Element as a Central Controller (PCECC, RFC 8283 / RFC 9050), using PCEP as a unified Southbound Interface (SBI) between the controller and Path Computation Clients (PCCs). Rather than replacing distributed routing outright, PCECC blends centralized global topology/bandwidth optimization (learned via IGP / BGP-LS, RFC 9552) with hop-by-hop or source-routed forwarding instructions pushed over PCEP (`PCInitiate`, `PCUpd`, `PCRpt`).

## 2. Core Deployment Use Cases

RFC 9689 details ten primary operational scenarios (plus four archival migration/cluster scenarios in Appendix A):

| Use Case                         | Mechanism & Control Plane Role                                                                                                                                                                                  |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **MPLS Label Management**        | PCECC partitions or manages router label spaces and optionally coordinates shared global label ranges across domains.                                                                                           |
| **SR-MPLS & SR Policy**          | Allocates Node-SIDs (from SRGB) and Adj-SIDs (from SRLB) via PCEP without IGP flooding; instantiates `<headend, color, endpoint>` SR Policies (RFC 9256) with BSIDs (RFC 9604) and ECMP/W-ECMP candidate paths. |
| **SRv6**                         | Allocates 128-bit `LOC:FUNCT:ARG` SRv6 SIDs (RFC 8986) and programs ingress SRH SID lists (RFC 8754 / RFC 9603).                                                                                                |
| **Static TE LSPs**               | Programs explicit incoming/outgoing label swaps at every transit hop for primary, end-to-end backup, and local bypass protection paths.                                                                         |
| **Load Balancing (MBH)**         | Dynamically computes N disjoint ECMP/UCMP TE LSPs across aggregation rings using TED and LSP-DB state to avoid oversubscription.                                                                                |
| **Inter-AS TE**                  | Uses BGP-LS peering with Route Reflectors across domains (or stateful H-PCE, RFC 8751) to provision primary/backup Inter-AS LSPs with optional BGP Peering-SIDs (RFC 9087).                                     |
| **Multicast P2MP/MP2MP LSPs**    | Programs branch replication labels directly on transit nodes, avoiding RSVP-TE P2MP / mLDP complexity, with end-to-end backup trees and PLR-to-Merge-Point local protection.                                    |
| **Traffic Classification & SFC** | Distributes PCEP Flow Specification rules (RFC 9168) to classify traffic into tunnels or Service Function Paths (`SPI`/`SI`, NSH RFC 8300).                                                                     |
| **Native IP (CCDR) & BIER**      | Orchestrates multi-session BGP next-hop steering (RFC 8821) and allocates BIER/BIER-TE bit positions (RFC 8279 / RFC 9262).                                                                                     |

## 3. Security and Resiliency Posture

Centralizing forwarding-table programming concentrates blast radius (central point of failure, DoS, and southbound message tampering). RFC 9689 highlights PCECC redundancy (RFC 8283) and recommends securing PCEP with TLS (`PCEPS`, RFC 8253) using X.509 certificate accept-lists or certificate attributes to authorize controller operations. No IANA actions are defined by RFC 9689.

### Relevance to `developing-today/code`

- Illustrates clean separation between global state planning (TED/LSP-DB) and explicit per-node forwarding instruction push, with strong mutual TLS + certificate-scoped authorization on the control channel and incremental brownfield migration (Appendix A.1 proxy pattern).

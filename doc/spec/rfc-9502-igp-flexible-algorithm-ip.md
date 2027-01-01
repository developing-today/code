# RFC 9502: IGP Flexible Algorithm in IP Networks

## Metadata

- **RFC:** 9502
- **Title:** IGP Flexible Algorithm in IP Networks
- **Published:** November 2023
- **Status:** Proposed Standard
- **Authors:** W. Britto (Juniper), S. Hegde (Juniper), P. Kaneriya (Juniper), R. Shetty (Juniper), R. Bonica (Juniper), P. Psenak (Cisco)
- **Working Group / Area:** IETF Link State Routing (LSR) Working Group / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC9502`
- **Canonical Reference:** `https://www.rfc-editor.org/info/rfc9502/`
- **Related Specifications:** RFC 9350 (IGP Flexible Algorithm), RFC 7981 (IS-IS Router Capability), RFC 7770 (OSPF Router Information LSA), RFC 8362 (OSPFv3 Extended-LSA), RFC 5286 (LFA), RFC 7490 (R-LFA)

## 1. Purpose and Scope

Base IGP Flexible Algorithm (RFC 9350) computes constraint-based paths (e.g., low-latency, high-bandwidth, affinity-constrained topologies) only for Segment Routing (SR-MPLS Prefix-SIDs and SRv6 Locators). RFC 9502 adds **native IPv4 and IPv6** as an independent Flexible Algorithm data plane so networks without SR/SRv6 -- such as 5G N3 gNodeB-to-UPF IP transport networks where each UPF IP address maps to an SLA -- can compute and install Flex-Algorithm-specific native IP forwarding paths in IS-IS, OSPFv2, and OSPFv3.

## 2. Core Architectural Principles (Sections 4, 5, 7, 8, 9)

- **Data-Plane-Independent FAD:** Flexible Algorithm Definitions (FADs) are advertised and agreed upon per RFC 9350 Sections 5-7 and shared across all data planes (SR, SRv6, IP).
- **Data-Plane-Specific Participation:** Participation in the IP Flexible Algorithm data plane **MUST** be signaled independently of SR/SRv6 participation and does not affect default algorithm `0`. Participation applies across all topologies in which the advertising router participates.
- **Topology Pruning:** When computing paths for a given IP Flex-Algorithm (`128..255`), all nodes that do not advertise participation in that IP Flex-Algorithm **MUST** be pruned from the topology.
- **Forwarding Installation:** Forwarding entries for IP Flex-Algorithm prefixes **MUST** be installed only on routers participating in the associated topology and algorithm, and **MUST NOT** be installed for non-participating Flex-Algorithms.
- **FAD M-Flag Not Applicable:** Because every IP Algorithm Prefix advertisement carries its own explicit `Algorithm` and `Metric`, the FAD M-flag does not apply; inter-area/inter-domain advertisements MUST use the metric field in the IP Algorithm Prefix advertisement.
- **Protection (Section 10):** LFA (RFC 5286) and R-LFA (RFC 7490) backup computations **MUST** be restricted to the Flex-Algorithm topology.

## 3. Signaling IP Flexible Algorithm Participation (Section 5)

### 3.1 IS-IS IP Algorithm Sub-TLV (Section 5.1)

Sub-TLV of IS-IS Router Capability TLV (RFC 7981):

- **Type:** `29` (1 octet)
- **Length:** Variable (1 octet)
- **Payload:** Sequence of 1-octet `Algorithm` values in `128..255`.
- **Rules:** MUST NOT cross level boundaries (Router Capability `S` bit MUST NOT be set). MUST NOT be advertised more than once per level; on duplicates from the same originator, select the first instance in the lowest-numbered LSP and ignore subsequent instances. Algorithms outside `128..255` MUST be ignored (SHOULD log error).

### 3.2 OSPF IP Algorithm TLV (Section 5.2)

Top-level TLV of the OSPF Router Information Opaque LSA (RFC 7770):

- **Type:** `21` (2 octets)
- **Length:** Variable (2 octets)
- **Payload:** Sequence of 1-octet `Algorithm` values in `128..255`.
- **Rules:** Area- or AS-scoped flooding REQUIRED (AS scope SHOULD NOT be used unless local policy dictates domain-wide flooding). On duplicates: prefer area-scoped LSA over AS-scoped; within same scope, prefer numerically smallest Instance ID (Opaque ID for OSPFv2 / Link State ID for OSPFv3) and first occurrence. Algorithms outside `128..255` MUST be ignored.

## 4. Advertising IP Flexible Algorithm Reachability (Section 6)

### 4.1 IS-IS IPv4 (Type 126) and IPv6 (Type 127) Algorithm Prefix Reachability TLVs (Sections 6.1, 6.2)

- Top-level LSP TLVs (`Type 126` for IPv4, `Type 127` for IPv6; IIH=n, LSP=y, SNP=n, Purge=n).
- Header: `Type (1B)`, `Length (1B)`, `Rsvd (4b, zero on TX)`, `MTID (12b, 0 legal)`.
- Prefix entry: `Metric (4B)`, `Flags (1B: bit 0 = D up/down leak bit, rest reserved)`, `Algorithm (1B: 128..255)`, `Pfx Length (1B)`, `Prefix (var)`, optional `Sub-tlv-len (1B)` + `Sub-TLVs`.
- **Leak Loop Prevention:** `D` bit MUST be set when leaking L2->L1; prefixes with `D` set MUST NOT be leaked L1->L2.
- **Conflict & Precedence Rules:**
  - Algorithms outside `128..255`: MUST ignore TLV (SHOULD log error).
  - Multiple advertisements for same prefix from **different originators** with **different algorithms**: MUST ignore ALL and install NO forwarding entry (SHOULD log error).
  - Prefix advertised in both base Algorithm 0 Prefix Reachability TLV and Algorithm Prefix Reachability TLV: base Algorithm 0 advertisement **MUST** be preferred.
  - IPv6 prefix advertised in both IS-IS SRv6 Locator TLV (RFC 9352) and IS-IS IPv6 Algorithm Prefix Reachability TLV: MUST ignore **both** and install NO forwarding entry.

### 4.2 OSPFv2 Sub-TLVs (Sections 6.3, 6.3.1)

Sub-TLVs of the OSPFv2 Extended Prefix TLV:

1. **OSPFv2 IP Algorithm Prefix Reachability Sub-TLV (`Type 6`, `Length 8`):**
   - Fields: `MT-ID (1B)`, `Algorithm (1B: 128..255)`, `Flags (1B: bit 0 = E bit)`, `Reserved (1B)`, `Metric (4B; 0xFFFFFFFF = unreachable)`.
   - Unlike Algorithm 0 prefixes, the OSPFv2 Extended Prefix TLV carries the reachability itself for IP Algorithm Prefixes.
   - Base Algorithm 0 prefix reachability takes strict precedence; cross-originator algorithm mismatch causes all to be ignored.
2. **OSPFv2 IP Forwarding Address Sub-TLV (`Type 7`, `Length 4`):**
   - Carries 4-octet `Forwarding Address` for AS External / NSSA External routes only (MUST be ignored for other route types and for Algorithm 0). Defaults to `0.0.0.0` if absent.

### 4.3 OSPFv3 IP Algorithm Prefix Reachability Sub-TLV (Section 6.4)

- Sub-TLV of OSPFv3 Intra-Area-Prefix, Inter-Area-Prefix, and External-Prefix TLVs (RFC 8362).
- **Type:** `35` (2B), **Length:** `8` (2B), **Fields:** `Algorithm (1B: 128..255)`, `Reserved (3B)`, `Metric (4B; 0xFFFFFFFF = unreachable)`.
- **NU-bit Mandate:** The `NU` bit in the parent TLV's `PrefixOptions` **MUST** be set so the prefix does not contribute to base Algorithm 0 reachability; if `NU` is unset, the receiver **MUST** ignore the Sub-TLV. Parent TLV metric is RECOMMENDED to be `LSInfinity`.
- Conflict with OSPFv3 SRv6 Locator TLV: MUST ignore **both** and install NO forwarding entry.

### 4.4 OSPF IP Flexible Algorithm ASBR Metric (IPFAAM) Sub-TLV (Section 6.5)

- Advertised by ABRs in OSPFv2 Extended Inter-Area ASBR TLV (`Type 2`, `Length 8`) and OSPFv3 Inter-Area-Router TLV (`Type 36`, `Length 8`).
- Fields: `Algorithm (1B: 128..255)`, `Reserved (3B)`, `Metric (4B)`.
- Base FAAM (RFC 9350) **MUST NOT** be used for IP Flex-Algorithm path calculation; IPFAAM **MUST** be used instead.

## 5. IANA Registrations (Section 11)

| Registry                                                    | Value        | Name / Description                                              |
| ----------------------------------------------------------- | ------------ | --------------------------------------------------------------- |
| OSPF Router Information (RI) TLVs                           | `21`         | IP Algorithm                                                    |
| IS-IS Sub-TLVs for Router CAPABILITY TLV                    | `29`         | IP Algorithm                                                    |
| IS-IS Top-Level TLV Codepoints                              | `126`, `127` | IPv4 / IPv6 Algorithm Prefix Reachability                       |
| OSPFv2 Extended Prefix TLV Sub-TLVs                         | `6`, `7`     | OSPFv2 IP Algorithm Prefix Reachability / IP Forwarding Address |
| OSPFv2 IP Algorithm Prefix Reachability Sub-TLV Flags (new) | Bit `0`      | E bit (`1..7` Unassigned; IETF Review or IESG Approval)         |
| OSPFv3 Extended-LSA Sub-TLVs                                | `35`, `36`   | OSPFv3 IP Algorithm Prefix Reachability / IPFAAM                |
| OSPFv2 Extended Inter-Area ASBR Sub-TLVs                    | `2`          | OSPF IP Flexible Algorithm ASBR Metric (IPFAAM)                 |

## 6. Security Considerations (Section 12)

Inherits RFC 9350 security considerations plus one new denial-of-service vector: an attacker can suppress reachability for a legitimate prefix in IP Flex-Algorithm `X` by advertising the same prefix in a different Flex-Algorithm `Y`, triggering the mandatory multi-originator mismatch ignore rule. Deploy IGP cryptographic authentication (IS-IS RFC 5304/5310, OSPFv2 RFC 2328/7474, OSPFv3 RFC 4552/5340) to mitigate unauthenticated injection.

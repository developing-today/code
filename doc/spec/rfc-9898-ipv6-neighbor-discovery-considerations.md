# RFC 9898: Neighbor Discovery Considerations in IPv6 Deployments

- **RFC:** 9898 (Informational, IETF V6OPS WG / OPS Area)
- **Published:** November 2025
- **Authors:** X. Xiao, E. Vasilenko, E. Metz, G. Mishra, N. Buraglio
- **DOI:** `10.17487/RFC9898`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9898/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9898 consolidates operational experience from more than 20 IPv6 Neighbor Discovery (ND) RFCs into a unified **15-issue inventory**, tracing all 15 operational and security failure modes back to **3 architectural root causes**, and evaluating mitigation strategies across a **4-group host-isolation taxonomy**.

## 2. Root Causes and 15-Issue Inventory

### 2.1 Root Cause 1: Reliance on Multicast (Issues 1-7)

1. **Issue 1 -- LLA DAD performance degradation:** Link-Local Address Duplicate Address Detection multicast overhead on large shared links.
2. **Issue 2 -- Unsolicited RA battery drain:** Periodic multicast Router Advertisements wake sleeping mobile/wireless hosts (see RFC 7772).
3. **Issue 3 -- GUA DAD performance degradation:** Global Unicast Address DAD multicast storms, amplified by privacy/temporary addresses.
4. **Issue 4 -- Router-to-host address resolution multicast:** Multicast Neighbor Solicitations from routers resolving host addresses.
5. **Issue 5 -- Host-to-host address resolution multicast:** Multicast NS traffic between peers on shared L2 domains.
6. **Issue 6 & Issue 7 -- Wireless DAD reliability failures:** Multicast packet loss and asymmetric rates on Wi-Fi / wireless media causing missed DAD collisions or false positives.

- _Note for further study:_ Randomized MAC address Neighbor Advertisement (NA) churn (RFC 9797).

### 2.2 Root Cause 2: Trusting All Nodes on Link (Issues 8-12)

8. **Issue 8 -- Source IP spoofing:** On-link hosts forging source IPv6 addresses.
9. **Issue 9 -- Denial of DAD:** Malicious hosts answering DAD probes to prevent legitimate hosts from configuring addresses.
10. **Issue 10 -- Rogue Router Advertisements:** Unauthorized hosts advertising fraudulent prefixes or default routes.
11. **Issue 11 -- Spoofed Redirects:** Malicious ICMPv6 Redirect messages hijacking on-link traffic.
12. **Issue 12 -- Replay attacks:** Replaying captured ND messages to poison Neighbor Caches.

### 2.3 Root Cause 3: Router NCE Creation on Demand (Issues 13-15)

13. **Issue 13 -- NCE exhaustion DoS:** Scanning unallocated addresses in a `/64` subnet forces routers to allocate INCOMPLETE Neighbor Cache Entries (RFC 6583).
14. **Issue 14 -- Router forwarding delay / packet buffering:** Initial packet loss or delay while waiting for reactive NS/NA resolution.
15. **Issue 15 -- Lack of address accountability:** Difficulty correlating SLAAC-generated IPv6 addresses to subscribers/devices without active registration (RFC 9686).

## 3. Four-Group Host-Isolation Mitigation Taxonomy (Sections 3-4)

| Group | Isolation Model                     | Representative Deployments / RFCs                                                                                                                                                | Issues Addressed & Key Trade-Offs                                                                                                                                                                                              |
| :---: | :---------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1** | **L3 + L2 Isolation**               | **MBBv6** (3GPP P2P bearer + unique `/64`, RFC 6459/7066/7278); **FBBv6** (TR-177 P2P or P2MP with OLT port isolation + DAD Proxy RFC 6957 + unique `/64` + unicast RA RFC 6085) | Solves **all 15 issues**. Trade-offs: L2 isolation cost (P2P vs Private VLAN RFC 5517), router interface scaling, router hair-pinning bottleneck, and breaks host-to-host link-local multicast (e.g., mDNS RFC 6762).          |
| **2** | **L3 Isolation**                    | **Unique Prefix Per Host (UPPH)** via SLAAC (RFC 8273) or DHCPv6-PD (RFC 9663)                                                                                                   | Most practical broad deployment model. Eliminates GUA multicast, NCE scan amplification, and cross-host L3 spoofing; leaves only LLA DAD perf/wireless issues and residual L2 on-link security concerns.                       |
| **3** | **Partial L2 Isolation**            | **WiND** for LLNs (RFC 6775/8505/8928/8929, PIO `L=0` -- solves all issues in LLNs); SARP (RFC 7586, expired); ND in TRILL (RFC 8302); Proxy ND in EVPN (RFC 9161)               | Reduces address-resolution multicast by intercepting or registering bindings at edge/fabric switches without full P2P links.                                                                                                   |
| **4** | **Non-Isolating Point Mitigations** | RFC 7772 (Issue 2); GRAND (RFC 9131, Issue 14); SAVI / RA-Guard (RFC 7039/6105/7113, Issues 8-12); RFC 6583 (partial Issue 13); RFC 9686 (Issue 15)                              | Targeted operational patches when topology cannot change. Also reviewed for completeness: Enhanced DAD (RFC 7527), VPWS ND Mediation (RFC 6575), SEND/CGA (RFC 3971/3972), ND Proxy (RFC 4389), and Optimistic DAD (RFC 4429). |

## 4. Security and IANA Considerations (Sections 5-6)

- **Security Considerations (Section 5):** Informational review of existing ND security threats and mitigations; introduces no new protocol vulnerabilities.
- **IANA Considerations (Section 6):** No IANA actions.

## 5. Operator Architecture Decision Guide

- **Cellular / Broadband Access:** Prefer **Group 1 (L3 + L2 Isolation)** with unique `/64` per subscriber and unicast RAs.
- **Enterprise / Campus Wi-Fi:** Prefer **Group 2 (UPPH via RFC 8273 or DHCPv6-PD RFC 9663)** combined with RA-Guard (RFC 6105/7113) and RFC 7772 power-saving RA timers.
- **Low-Power Lossy Networks (LLNs):** Use **WiND (RFC 8505/8928/8929)** with `PIO L=0`.
- **Legacy Shared-VLAN Segments:** Combine **GRAND (RFC 9131)**, **SAVI (RFC 7039)**, **RA-Guard**, and **RFC 6583** NCE rate limiting/prioritization.

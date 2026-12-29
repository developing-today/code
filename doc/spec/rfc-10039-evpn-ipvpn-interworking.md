# RFC 10039: Interconnecting EVPN and IPVPN Domains

## Metadata

- **Document:** RFC 10039
- **Title:** Interconnecting EVPN and IPVPN Domains
- **Status:** Proposed Standard (IETF Standards Track, BESS Working Group, Routing Area)
- **Published:** September 2026
- **DOI:** `10.17487/RFC10039`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10039/
- **Authors:** J. Rabadan (Ed., Nokia), A. Sajassi (Ed., Cisco), J. Drake, W. Lin, J. Uttaro, A. Simpson
- **Updates:** RFC 4271 (BGP best-path selection ONLY for IPVPN SAFI 128 and EVPN SAFI 70 when D-PATH is used)
- **Key Normative References:** RFC 4271, RFC 4364, RFC 4659, RFC 4760, RFC 7311, RFC 7432, RFC 7606, RFC 8365, RFC 9135, RFC 9136, RFC 9252

## 1. Scope and Interworking Architecture

RFC 10039 defines control-plane procedures for interconnecting Ethernet VPN (EVPN, SAFI 70) and IPVPN (SAFI 128) domains -- as well as multiple domains of the same SAFI -- without introducing routing loops or suboptimal forwarding. It treats three route types collectively as Inter-Subnet Forwarding (ISF) routes:

- **IPVPN routes:** AFI 1/2, SAFI 128 (RFC 4364 / RFC 4659).
- **EVPN Route Type 2 (RT-2):** MAC/IP Advertisement routes carrying IP host routes (RFC 9135).
- **EVPN Route Type 5 (RT-5):** IP Prefix routes (RFC 9136).

### 1.1 Interworking PE Roles

| Role                     | Function                                                                                                                                                                   |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Composite PE**         | Connects to a single composite domain and advertises a local IP-VRF prefix simultaneously via both EVPN (SAFI 70) and IPVPN (SAFI 128) to Route Reflectors (RRs) or peers. |
| **Gateway PE**           | Interconnects two or more distinct routing domains; imports ISF routes into an IP-VRF and re-originates them into another domain using the same or a different ISF SAFI.   |
| **Composite/Gateway PE** | Performs both Composite PE and Gateway PE functions for an IP-VRF.                                                                                                         |

## 2. BGP Domain Path (D-PATH) Attribute

RFC 10039 defines a new optional transitive BGP Path Attribute to track the sequence of domains traversed by an ISF route across Gateway PEs:

- **IANA BGP Path Attribute Code:** `36` (`BGP Domain Path (D-PATH)`).
- **Activation:** Disabled by default; MUST be explicitly enabled on Gateway PEs participating in interworking.
- **Wire Format:** A sequence of one or more **Domain Segments**:
  - **Domain Segment Length (1 octet):** Number `N` of domains in this segment (`1 <= N <= 255`). If prepending a domain would overflow 255 entries in the leading segment, the Gateway PE prepends a new Domain Segment.
  - **Domain Segment Value (`N * 7` octets):** Each domain entry is 7 octets:
    - `DOMAIN-ID` (6 octets): 4-octet Global Administrator + 2-octet Local Administrator.
    - `ISF_SAFI_TYPE` (1 octet): `0` = Gateway PE local ISF route (non-EVPN/IPVPN origin such as static/IGP/CE BGP), `70` = EVPN (SAFI 70), `128` = IPVPN (SAFI 128).
- **Ordering:** Leftmost entry is the most recently added domain; rightmost entry is the Domain of Origin.

## 3. Loop Detection and Error Handling

### 3.1 Loop Detection

When a Gateway PE imports an ISF route carrying a `D-PATH` attribute into an IP-VRF:

- It compares every `DOMAIN-ID` in `D-PATH` against all local `DOMAIN-ID` values configured on that IP-VRF, **ignoring** the `ISF_SAFI_TYPE` octet.
- If any `DOMAIN-ID` matches a local `DOMAIN-ID`, the route is flagged as **`looped`** and MUST NOT be re-exported to any other domain.

### 3.2 Malformed Attribute Handling (RFC 7606)

A `D-PATH` attribute is malformed if any of the following occur:

1. Total attribute value length is less than `8` octets.
2. Any Domain Segment has `Domain Segment Length == 0`.
3. `1 + 7 * N` exceeds the remaining unread length of the attribute.
4. Fewer than `8` octets remain after parsing a complete Domain Segment (when remaining length is non-zero).
5. `D-PATH` is received on any AFI/SAFI other than IPVPN (SAFI 128) or EVPN (SAFI 70).

On any malformed `D-PATH`, the receiver MUST apply RFC 7606 **`treat-as-withdraw`**. If duplicate `D-PATH` attributes appear in a single UPDATE, all instances after the first MUST be discarded. A PE MUST strip `D-PATH` before advertising SAFI 1 routes to Customer Edge (CE) routers.

## 4. Path Attribute Propagation Modes

When a Gateway PE re-originates an ISF route from one domain into another, it operates in one of two modes:

1. **No Propagation Mode (Default):** Re-initializes BGP path attributes for the target domain and does not propagate `D-PATH`.
2. **Uniform Propagation Mode:** Propagates only a strict allow-list of attributes across domains:
   - `AS_PATH`: preserved when re-advertising to IBGP peers; prepend the IP-VRF's local ASN when re-advertising to EBGP peers.
   - `D-PATH`: propagated only for IPVPN (SAFI 128) and EVPN (SAFI 70), with the receiving domain's `<DOMAIN-ID : ISF_SAFI_TYPE>` prepended.
   - IBGP-only attributes: `LOCAL_PREF`, `ORIGINATOR_ID`, `CLUSTER_ID`.
   - Metric attributes: `MED`, `AIGP` (RFC 7311).
   - Communities: `COMMUNITY`, `EXTENDED_COMMUNITY`, `LARGE_COMMUNITY`, **excluding**:
     - BGP Encapsulation Extended Communities (RFC 9012),
     - Route Targets (re-initialized per target domain export policy), and
     - EVPN-specific Extended Communities.

### 4.1 Route Aggregation (Section 5.3)

- A Gateway PE MUST NOT aggregate routes that would require generating an `AS_SET` (aligned with RFC 9774).
- A Gateway PE SHOULD only aggregate ISF routes when all contributing routes contain the exact same set of `DOMAIN-ID` members in their `D-PATH` attributes.

## 5. ISF Best-Path Selection (Updates RFC 4271)

For routes imported into an IP-VRF when `D-PATH` is enabled, RFC 10039 modifies the RFC 4271 BGP Decision Process for IPVPN (SAFI 128) and EVPN (SAFI 70) as follows:

1. Compare `LOCAL_PREF` (standard RFC 4271).
2. **Prefer shortest `D-PATH`:** Count total domain entries across all segments (a route with no `D-PATH` has length `0`). Applies only to IP-VRF-imported routes.
3. Continue standard RFC 4271 tie-breakers (`AS_PATH` length, `ORIGIN`, `MED`, EBGP over IBGP, IGP cost to next hop).
4. **EVPN Route Type preference:** Prefer EVPN RT-2 (MAC/IP) over EVPN RT-5 (IP Prefix) for the same prefix.
5. **EVPN vs. Non-EVPN tie-break:** If ECMP across ISF SAFIs is enabled, retain both EVPN and non-EVPN paths; otherwise prefer EVPN over non-EVPN.

## 6. Conformance Checklist

- [ ] Implement BGP Path Attribute `36` (`D-PATH`) with 7-octet `<DOMAIN-ID:ISF_SAFI_TYPE>` entries and 255-entry segment overflow handling.
- [ ] Enforce `treat-as-withdraw` (RFC 7606) for malformed `D-PATH` or non-IPVPN/EVPN AFI/SAFI carriage, and strip `D-PATH` toward SAFI 1 CEs.
- [ ] Detect loops by matching any `DOMAIN-ID` against local IP-VRF `DOMAIN-ID`s regardless of `ISF_SAFI_TYPE`.
- [ ] Enforce Uniform Propagation Mode allow-list and strip Encapsulation, Route Target, and EVPN-specific Extended Communities on re-origination.
- [ ] Insert shortest-`D-PATH` check immediately after `LOCAL_PREF` and RT-2 > RT-5 / EVPN preference rules in IP-VRF best-path selection.

# RFC 9723: BGP Colored Prefix Routing (CPR) for Services Based on Segment Routing over IPv6 (SRv6)

## Metadata

- **RFC:** 9723
- **Title:** BGP Colored Prefix Routing (CPR) for Services Based on Segment Routing over IPv6 (SRv6)
- **Published:** May 2025
- **Authors:** H. Wang, J. Dong, K. Talaulikar, T. Han, R. Chen
- **Status:** Informational
- **Stream / Working Group:** IETF / Inter-Domain Routing (IDR) / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC9723`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9723/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Design Overview

RFC 9723 defines **Colored Prefix Routing (CPR)**, an operational methodology for establishing end-to-end intent-aware inter-domain paths for SRv6 services across multiple Autonomous Systems (ASes) belonging to the same trusted domain (RFC 8402 Section 8).

Instead of introducing a new BGP SAFI or inter-domain MPLS/SRv6 transport labels (as in BGP-LU / RFC 8277 or BGP-CAR/BGP-CT), CPR reuses:

- Existing **BGP IPv6 Unicast (`AFI/SAFI = 2/1`)** (RFC 2545).
- Existing **BGP Color Extended Community** (RFC 9012 / RFC 9256).
- **Longest Prefix Matching (LPM)** of SRv6 Service SIDs (RFC 9252) onto Colored SRv6 locator sub-prefixes.

Because no dedicated inter-domain transport SID or label is needed in the data plane, encapsulation overhead is minimized and incremental deployment across legacy transit ASes is straightforward.

## 2. Control-Plane Procedures (Section 2)

### 2.1 Colored Prefix Allocation (Section 2.1)

To support `N` distinct intents on a PE node, allocate `N` SRv6 locators (e.g., splitting a base locator `2001:db8:aaaa:1::/64` into 16 sub-locators `2001:db8:aaaa:1:0000::/68` through `2001:db8:aaaa:1:F000::/68`), associating each sub-locator with a distinct intent/color (such as low-delay or high-bandwidth).

### 2.2 Colored Prefix Advertisement (Section 2.2)

- The originating PE advertises BGP IPv6 unicast (`AFI/SAFI = 2/1`) routes for each Colored Prefix (`PE3:CL1::`, `PE3:CL2::`) tagged with its corresponding Color Extended Community (`C1`, `C2`), plus the uncolored base locator `PE3:BL`.
- ASBRs propagate CPR routes across AS boundaries updating next-hop to self while preserving the Color Extended Community when color-to-intent mappings are consistent across ASes (or rewriting the color via border color-mapping policy if domains use different color IDs for the same intent).
- Across MPLS-based intermediate domains, CPR routes may either remain `AFI/SAFI = 2/1` resolved via policy onto intra-domain MPLS LSPs, or use IPv6 Labeled Unicast (`AFI/SAFI = 2/4`).

### 2.3 Intra-Domain Path Resolution (Section 2.3)

Each receiving ingress PE or domain border node resolves a CPR route to an intra-domain color-aware path keyed by the tuple **`(Next-Hop N, Color C)`**, backed by any of:

- SRv6 Policy
- SR-MPLS Policy
- SRv6 Flex-Algo
- SR-MPLS Flex-Algo
- RSVP-TE

### 2.4 Service Route Advertisement and Steering (Sections 2.4--2.5)

- SRv6 service SIDs (e.g., `End.DT4` `PE3:CL1:DT::`) are allocated from the Colored Prefix matching the service's intent and advertised using RFC 9252 (inter-domain VPN Option C, next-hop unchanged). Because intent is encoded in the SID prefix, the service route itself does not need to carry the Color Extended Community.
- At the ingress PE and each domain border node, the outer IPv6 destination address (the SRv6 Service SID) is matched by LPM against installed CPR routes, steering the packet into the corresponding `(N, C)` intra-domain intent-aware tunnel.

## 3. Data-Plane Encapsulation and Forwarding (Section 3)

### 3.1 Over SRv6 Intra-Domain Paths (Section 3.1)

Using `H.Encaps.Red` (RFC 8986), ingress `PE1` encapsulates customer packet `C-pkt` with outer SRv6 service SID `PE3:CL1.DT6` and pushes AS1's SRv6 Policy SID list `<P1, ASBR11>`. At AS boundaries (`ASBR11 -> ASBR21` and `ASBR23 -> ASBR31`), only the base outer IPv6 header `(PE1, PE3:CL1.DT6)(C-pkt)` traverses the inter-AS link; each receiving ASBR matches `PE3:CL1.DT6` to its local `(N, C1)` SRv6 Policy or Flex-Algo path.

### 3.2 Over MPLS Intra-Domain Paths (Section 3.2)

In MPLS transit ASes, border routers resolve the IPv6 CPR route over color-aware SR-MPLS Policy, SR-MPLS Flex-Algo, or RSVP-TE LSPs (analogous to 6PE, RFC 4798), pushing/popping only intra-domain MPLS label stacks while carrying `(PE1, PE3:CL1.DT6)(C-pkt)` across inter-AS links.

## 4. Operational and Security Considerations (Sections 4--6)

- **Disable Aggregation:** Route aggregation MUST NOT collapse IPv6 unicast routes carrying a Color Extended Community into the covering base locator prefix.
- **Unique Color per Prefix:** Advertising the same Colored Prefix with different Color Extended Communities in a domain is a misconfiguration.
- **Legacy Transit Fallback:** Transit ASes that do not support CPR ignore the Color Extended Community, forward over best-effort intra-domain paths to `N`, and re-advertise the route downstream with next-hop-self, preserving intent-aware forwarding in CPR-capable ASes.
- **Boundary Filtering (`5f00::/16`):** Using RFC 9602's `5f00::/16` SRv6 SID block, operators can default-drop `5f00::/16` at administrative boundaries while explicitly permitting trusted-domain Colored Prefixes.
- **Security & Table Scale:** Infrastructure Colored Prefixes add a small route count proportional to supported intents. On-path observers inside the trusted domain can infer packet intent from the Colored Prefix. Inherits RFC 4271, RFC 4272, and RFC 8754 security considerations.
- **IANA:** No IANA actions.

## 5. References

- **Normative:** RFC 2545, RFC 4271, RFC 4272, RFC 8402, RFC 8754, RFC 8986, RFC 9012, RFC 9252, RFC 9256.
- **Informative:** RFC 3031, RFC 3032, RFC 4798, RFC 8277, RFC 8660, RFC 9602, `draft-ietf-idr-bgp-car-16`, `draft-ietf-idr-bgp-ct-39`, `draft-hr-spring-intentaware-routing-using-color-04`, `draft-ietf-spring-srv6-mpls-interworking-00`.

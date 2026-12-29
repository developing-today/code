# Track C Research Supplement (C901-C903): BGP Colored Prefix Routing (CPR) for Services Based on SRv6 (RFC 9723)

- **Batch**: `21513-b681` (`primary-producer-seat`)
- **Track / Items**: Track C (`C901`, `C902`, `C903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9723 - BGP Colored Prefix Routing (CPR) for Services Based on Segment Routing over IPv6 (SRv6)](https://www.rfc-editor.org/info/rfc9723/) (May 2025, Informational, IDR WG / RTG Area, Authors: H. Wang, J. Dong, K. Talaulikar, T. Han, R. Chen, DOI: https://doi.org/10.17487/RFC9723)

## 1. C901: Zero-Extension Multi-AS Intent-Aware Routing Design

BGP Colored Prefix Routing (CPR) provides end-to-end intent-aware routing for SRv6 services across multi-AS trusted domains without introducing any new BGP protocol extensions or IANA codepoints. Instead, CPR composes two deployed mechanisms:

- Standard BGP IPv6 Unicast (`AFI/SAFI = 2/1`, RFC 2545) to advertise per-intent SRv6 sub-locators (called **Colored Prefixes**).
- The BGP Color Extended Community (RFC 9012 / RFC 9256) attached to those Colored Prefix advertisements to signal the required transport intent.

### Sub-Locator Allocation and Service Steering

Rather than advertising a single uncolored locator and carrying Color Extended Communities on every VPN service route, an egress PE partitions its base SRv6 locator (for example, splitting a base `/64` prefix `2001:db8:aaaa:1::/64` into 16 `/68` sub-locators) so each sub-locator corresponds to a distinct transport intent.

- SRv6 VPN services (RFC 9252, Option C inter-AS) allocate Service SIDs (such as `End.DT4` and `End.DT6`) directly out of the Colored Prefix matching the service's intent.
- Ingress PEs steer service packets purely via longest-prefix match onto the Colored Prefix, removing the need for Color Extended Communities on service routes and avoiding extra transport SIDs or MPLS label swaps at intermediate domains.

## 2. C902: Border Resolution, Encapsulation Modes, and Color Translation

At each domain border node (ASBR / ABR), CPR routes are resolved using the tuple **`(Next-Hop N, Color C)`** against local intra-domain intent-aware transport mechanisms:

| Intra-Domain Transport                   | Encapsulation / Forwarding Behavior                                                                       |
| :--------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| **SRv6 Policy**                          | Resolves `(N, C)` to an SRv6 Policy using `H.Encaps.Red` (RFC 8986) or equivalent SRH insertion.          |
| **SRv6 Flex-Algo**                       | Resolves `(N, C)` to an SRv6 Flexible Algorithm locator path within the domain.                           |
| **SR-MPLS Policy / Flex-Algo / RSVP-TE** | Supports MPLS transit domains via 6PE-like MPLS encapsulation (or `AFI/SAFI = 2/4` IPv6 Labeled Unicast). |

### Inter-AS Color Mapping and Legacy Fallback

- **Color Translation**: When adjacent autonomous systems assign different numeric Color values to the same transport intent, border nodes apply local color-mapping policies on export/import to rewrite the Color Extended Community cleanly.
- **Legacy Transit Compatibility**: Transit ASes that do not implement CPR color-based resolution simply ignore the Color Extended Community, resolve the route via best-effort routing to `Next-Hop N`, and continue propagating the Colored Prefix onward.

## 3. C903: Operational Guardrails, Security, and Protocol Trade-Offs

### Mandatory Operational Rules

- **No Route Aggregation**: Route aggregation MUST be disabled for IPv6 unicast routes carrying Color Extended Communities; aggregating Colored Prefixes into a covering summary destroys per-intent sub-locator granularity and breaks intent steering.
- **Boundary Prefix Filtering**: Following RFC 9602, operators should filter the dedicated SRv6 SID prefix block (`5f00::/16`) at domain boundaries using a default-drop policy that explicitly permits only active Colored Prefixes.
- **On-Path Observability**: Because intent maps directly to IPv6 sub-locator prefixes, an on-path observer inside the trusted domain can infer service intent classes from destination prefix bits.

### Comparison with BGP-CAR and BGP-CT

- **Versus BGP-CAR**: BGP-CAR defines a dedicated SAFI (`AFI/SAFI` for Color-Aware Routes), whereas CPR reuses existing `AFI/SAFI = 2/1` IPv6 Unicast with zero new wire extensions.
- **Versus BGP-CT**: BGP-CT relies on transport classes with additional transport SIDs or MPLS label swapping across domains, whereas CPR embeds intent into the SRv6 locator hierarchy so Option C service SIDs steer directly without extra transport encapsulation layers at every hop.

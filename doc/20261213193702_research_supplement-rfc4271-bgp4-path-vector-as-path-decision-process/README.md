# Research Supplement: RFC 4271 -- Border Gateway Protocol 4 (`BGP-4`) Path Attributes & Decision Process

- **Batch**: `21513-b124` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B163`-`B165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes classless inter-domain path-vector routing, core path attributes (`AS_PATH`, `LOCAL_PREF`, `NEXT_HOP`, `ATOMIC_AGGREGATE`), and operational peer protections from [RFC 4271: A Border Gateway Protocol 4 (BGP-4)](https://www.rfc-editor.org/info/rfc4271/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Classless Prefix Routing & `AS_PATH`

- **CIDR Reachability**: BGP-4 replaces legacy classful networks with arbitrary IP prefix/length tuples (supernetting/CIDR) carried in `UPDATE` messages alongside path attributes.
- **`AS_PATH` Loop Detection & Prepending**: Each Autonomous System (`AS`) traversing an eBGP boundary prepends its AS number to `AS_PATH`. A BGP speaker detects routing loops by checking whether its own AS already appears in a received `AS_PATH`. RFC 4271 explicitly allows a speaker to include **multiple instances of its own AS** in `AS_PATH` (AS-path prepending) for inter-AS inbound traffic engineering.

### 2.2 Route Selection Attributes, Prefix Bounds & Session Security

- **`LOCAL_PREF` & `NEXT_HOP`**: `LOCAL_PREF` (exchanged among iBGP peers within an AS) lets operators express local policy preference across exit paths; `NEXT_HOP` specifies the IP address of the border router to reach the advertised prefix (distinguishing immediate peer next-hop from third-party/iBGP next-hop resolution).
- **Route Aggregation & Prefix Caps**: `ATOMIC_AGGREGATE` and `AGGREGATOR` record when overlapping prefixes are summarized with potential path-attribute loss. RFC 4271 also defines procedures for imposing an **upper bound on the number of prefixes** accepted from a peer to protect router memory and control planes against route leaks.
- **Transport Authentication**: RFC 4271 deprecated legacy Marker-field authentication and requires BGP-4 implementations to support TCP MD5 (`RFC 2385`, later superseded in modern deployments by TCP-AO) to protect BGP sessions against TCP reset and injection attacks.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                 | Guardrail                                                                                           |
| ------------------------------------------------------ | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Control-plane memory exhaustion from peer route leaks  | Accepting unbounded `UPDATE` prefix counts from eBGP neighbors             | Enforce strict per-peer `maximum-prefix` thresholds and prefix-list / RPKI origin filters           |
| Suboptimal or asymmetric exit routing inside an AS     | Inconsistent `LOCAL_PREF` policies or unresolved iBGP `NEXT_HOP` recursion | Standardize `LOCAL_PREF` tiers at AS edges and verify IGP reachability for all `NEXT_HOP` addresses |
| Session hijacking or TCP RST spoofing on peering links | Running unauthenticated BGP TCP sessions across shared IXPs                | Enable TCP MD5 / TCP-AO authentication plus GTSM (TTL security) on eBGP sessions                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 4271: A Border Gateway Protocol 4 (BGP-4) -- RFC Editor](https://www.rfc-editor.org/info/rfc4271/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Control-plane memory exhaustion from peer route leaks | Accepting unbounded `UPDATE` prefix counts from eBGP neighbors | Enforce strict per-peer `maximum-prefix` thresholds and prefix-list / RPKI origin filters |
  | Suboptimal or asymmetric exit routing inside an AS | Inconsistent `LOCAL_PREF` policies or unresolved iBGP `NEXT_HOP` recursion | Standardize `LOCAL_PREF` tiers at AS edges and verify IGP reachability for all `NEXT_HOP` addresses |
  | Session hijacking or TCP RST spoofing on peering links | Running unauthenticated BGP TCP sessions across shared IXPs | Enable TCP MD5 / TCP-AO authentication plus GTSM (TTL security) on eBGP sessions |

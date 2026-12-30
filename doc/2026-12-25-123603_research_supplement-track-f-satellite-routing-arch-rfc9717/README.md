# Satellite Network Routing Architecture Supplement (RFC 9717)

- **Batch**: 21513-b679 (Track F: F898-F900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9717, _A Routing Architecture for Satellite Networks_ (January 2025, Informational, Independent Submission Stream)
- **Author**: T. Li
- **Source URL**: https://www.rfc-editor.org/info/rfc9717/
- **DOI**: https://doi.org/10.17487/RFC9717

## 1. Constellation Dynamics and Protocol Baseline (F898)

RFC 9717 outlines an informational routing architecture for large-scale LEO, MEO, and GEO satellite constellations scaling from tens of thousands up to 1,000,000 satellites connected by free-space optical Inter-Satellite Links (ISLs) without requiring new protocol extensions. Intra-orbit ISLs remain relatively persistent, whereas inter-orbit ISLs experience continual orbital churn, including counter-rotating parallel orbits with relative velocities near 34,000 mph (55,000 kph).

To decouple user mobility from constellation routing:

- **SR-MPLS Data Plane**: Uses SR-MPLS (RFC 8402 / RFC 8660) with Topology-Independent Loop-Free Alternate (TI-LFA) to prevent micro-loops during topology transitions.
- **Prefix Isolation**: Each satellite carries a Node SID, while user terminals receive IP prefixes from local ground gateways that advertise them into BGP. No user or Internet IP prefixes are carried inside the satellite IGP.

## 2. Scaling with IS-IS Stripes and Area Proxy (F899)

To avoid flat-IGP flooding collapse at constellation scale, RFC 9717 partitions adjacent orbits into narrow IS-IS Level-1 areas called **"stripes"**, keeping area topologies contiguous and resistant to partitioning. All satellites run as L1L2 routers over unnumbered ISL interfaces.

Applying **IS-IS Area Proxy (RFC 9666)** collapses each L1 stripe into a single L2 Link-State PDU (LSP) and an Area SID:

| Constellation Scale  | Stripes | Satellites / Stripe | L1 LSDB Entries | L2 LSDB Entries |
| -------------------- | ------- | ------------------- | --------------- | --------------- |
| 1,000,000 satellites | 1,000   | 1,000               | 1,000           | 1,000           |

- **On-Stripe Forwarding**: Uses a single `Node SID`.
- **Off-Stripe Forwarding**: Uses a 2-label stack `(Area SID, Node SID)` toward a destination satellite, or `(Area SID', Gateway SID)` for return traffic to a ground gateway.
- **Traffic Engineering**: Gateways or a Path Computation Element (PCE) can push explicit SR label stacks to steer around congested ISLs.

## 3. Scheduled Topology Changes and Security (F900)

- **Link Additions**: Wait for standard IS-IS adjacency liveness before installing routes; routes are never pre-installed prior to physical optical link bring-up.
- **Scheduled Link Deletions**: Because orbital disconnects are physically predictable from ephemeris data, nodes proactively raise IGP link metrics ahead of scheduled teardown so IGP and PCE paths converge smoothly before packet loss occurs. Schedule distribution can leverage YANG models such as `draft-ietf-tvr-schedule-yang`.
- **Control-Plane Security**: Relies on standard IS-IS cryptographic authentication (RFC 5304 / RFC 5310) to protect adjacency and LSP integrity across space and ground segments.

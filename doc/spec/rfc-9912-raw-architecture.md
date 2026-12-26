# RFC 9912: Reliable and Available Wireless (RAW) Architecture

- **Status:** Informational (April 2026)
- **Category:** IETF Consensus (Deterministic Networking Working Group, Routing Area)
- **Author:** P. Thubert (Ed.)
- **DOI:** `10.17487/RFC9912`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9912/
- **Builds On:** RFC 8655 (DetNet Architecture), RFC 8557, RFC 9551, RFC 9913
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9912 extends the Deterministic Networking (DetNet) architecture (RFC 8655) to heterogeneous networks containing wired and wireless segments. Unlike wired links where packet loss is typically rare and independent, wireless media suffer from transient, correlated transmission loss caused by multipath fading, co-channel interference (forming a spectrum-level Shared Risk Link Group), and moving obstacles in the Fresnel zone.

RAW meets application Service Level Objectives (SLOs) -- bounded latency, Packet Delivery Ratio (PDR), and Maximum Consecutive Loss (MCL) -- without flooding the shared radio spectrum or draining battery-constrained devices. It achieves this by introducing an in-network control loop in the DetNet Network Plane anchored by a **Point of Local Repair (PLR)** in the DetNet Service sub-layer.

## 2. Core Abstractions and Terminology (Sections 3--5)

- **Recovery Graph (Section 3.3.2):** A Layer 3 reversible networking graph with one ingress and one egress edge node that coalesces all feasible DetNet paths (main and backup **protection paths**) between them. Vertices are DetNet relay nodes (PREOF-capable); edges are **segments** (strict sequences of DetNet transit nodes) that may be forward (unidirectional toward egress) or crossing (bidirectional). Equates to a 6TiSCH Track (RFC 9030).
- **Strict vs. Loose Deployment Models (Section 5.3):**
  - _Strict Model:_ Continuous end-to-end DetNet service across all hops; RAW OAM observes every link and enforces bounded latency end to end.
  - _Loose Model:_ Traverses an opaque non-RAW underlay (e.g., Radio Access Protection across Wi-Fi and 5G into a wired tunnel); RAW observes first-hop RANs and end-to-end metrics, trading strict end-to-end latency bounds for technology and spectrum diversity.
- **Lower-Layer API (LL API, Section 3.4.6):** Technology-dependent cross-layer interface (e.g., DLEP per RFC 8175, L2 triggers) that exposes radio gauges (RSSI, LQI, PER, ETX) upward to the PLR and pushes reliability/timing hints (bounded ARQ retries, MCS adaptation, unicast vs. multicast overhearing, constructive interference) downward.
- **L3 Flow Identification (Section 3.4.4):** Uses the DetNet 6-tuple (5-tuple + DSCP; IPv6 Flow Label is not used for this purpose).
- **High-Availability Pillars (Section 4.1):** Elimination of single points of failure (spatial, time, frequency, code, and technology diversity), reliable crossover without slow Controller Plane intervention, and prompt failure notification.

## 3. Timescale Separation and the RAW OODA Control Loop (Section 6)

Because Controller Plane routing (PCE / YANG / distributed IGP) operates at milliseconds-to-seconds timescales on long-term aggregated statistics, it cannot react to sub-second radio flaps. RAW separates routing from forwarding timescales using an **OODA** loop inside the Network Plane:

| OODA Step   | RAW Function                | Mechanism & Timescale                                                                                                                         |
| ----------- | --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **Observe** | RAW OAM (MEPs/MIPs)         | In-situ OAM (RFC 9378), active probing of unused segments, BFD/STAMP, DLEP / L2 triggers                                                      |
| **Orient**  | Orientation Function        | Reports aggregated statistics to Controller Plane Function (CPF); ingests pre-computed reflex DetNet paths and link-quality prediction models |
| **Decide**  | Point of Local Repair (PLR) | Microsecond-to-millisecond local forwarding selection over pre-installed protection paths using instantaneous metrics                         |
| **Act**     | PREOF + LL API              | Dynamic path swapping, selective packet replication/elimination/ordering, and L2 retry/coding hints                                           |

## 4. Security Considerations (Section 7)

- **Collocated DoS Resilience:** Multi-path frequency, spatial, and technology diversity naturally mitigates single-channel jamming once the PLR reroutes around degraded segments.
- **Layer 2 Encryption Trade-Off:** Per-pair MAC encryption prevents promiscuous overhearing optimizations across neighboring relays.
- **Forced Access / Battery Depletion:** An attacker jamming a free unlicensed link (e.g., Wi-Fi) can force traffic onto metered access (e.g., 3GPP 5G) or force excessive ARQ/FEC retries that drain battery-operated nodes.
- **IANA Considerations:** None (Section 8).

## 5. Implementation Checklist for `developing-today/code`

1. Model recovery graphs separately from active DetNet paths so a PLR can switch among pre-installed protection paths without Controller Plane round trips.
2. Implement timescale dampening between instantaneous L2 triggers/OAM signals and long-term CPF link metrics to prevent path-selection oscillations.
3. Expose an abstract LL API boundary supporting DLEP/L2 metrics ingest and bounded-latency retry/diversity hints.
4. Track Precision Availability Metrics (PAMs, RFC 9544) including Maximum Consecutive Loss (MCL) alongside PDR and latency bounds.

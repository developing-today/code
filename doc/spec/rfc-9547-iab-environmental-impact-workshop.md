# RFC 9547: Report from the IAB Workshop on Environmental Impact of Internet Applications and Systems, 2022

## Document Metadata

| Field               | Value                                                                                           |
| ------------------- | ----------------------------------------------------------------------------------------------- |
| RFC                 | RFC 9547                                                                                        |
| Title               | Report from the IAB Workshop on Environmental Impact of Internet Applications and Systems, 2022 |
| Published           | February 2024                                                                                   |
| Category            | Informational                                                                                   |
| Stream              | Internet Architecture Board (IAB)                                                               |
| Authors             | J. Arkko, C. S. Perkins, S. Krishnan                                                            |
| DOI                 | 10.17487/RFC9547                                                                                |
| Canonical URL       | https://www.rfc-editor.org/info/rfc9547/                                                        |
| Updates / Obsoletes | None                                                                                            |
| Tracking            | Refs #21513, Refs #18437, Refs #20785                                                           |

## 1. Scope and Consensus Status

RFC 9547 records the discussions, findings, and follow-up actions from the IAB online workshop held in December 2022 across four half-day sessions. The workshop reviewed 26 accepted position papers with 73 participants and was co-chaired by program committee chairs Jari Arkko and Lars Eggert.

Key consensus boundary:

- Views documented in RFC 9547 represent workshop participant perspectives rather than formal IAB consensus or Internet Standards Track mandates.
- The specification serves as an architectural baseline for follow-on work across IETF working groups, IRTF research groups, and the IAB `e-impact` program.

## 2. Workshop Structure and Core Findings

### 2.1 Session 1: The Big Picture

Participants framed Internet sustainability across four foundational dimensions:

1. **Direct vs. Indirect Impacts**: Internet infrastructure has direct environmental footprints (manufacturing, power draw, cooling, e-waste) alongside indirect enabling effects (avoided travel, remote collaboration, smart-grid optimization). Both must be accounted for without double-counting or cherry-picking.
2. **Carbon Footprint vs. Raw Energy**: Pure watt-hour metrics are insufficient because electricity generation carbon intensity varies widely by geography and time of day. Carbon-aware metrics must distinguish renewable or low-carbon energy from fossil-heavy grid mixes.
3. **Continuous Incremental Improvement**: Rather than waiting for a single architectural overhaul, protocol designers and operators should pursue continuous, measurable efficiency gains across the stack.
4. **Climate Justice**: Environmental costs and benefits are unevenly distributed globally; engineering choices should avoid shifting carbon or e-waste burdens onto vulnerable regions.

### 2.2 Session 2: Understanding Impacts

Key empirical and modeling conclusions from Session 2:

- **End-User Devices Dominate ICT Footprint**: End-user devices (lifecycle manufacturing plus operational energy) account for the largest fraction of overall ICT environmental impact compared to core network transit alone.
- **Measurement Rigor and Unit Accuracy**: Workshop participants highlighted widespread public and media calculation errors (for example, confusing megabytes per second `MBps` with megabits per second `Mbps` when estimating streaming energy), underscoring the need for transparent, peer-reviewed methodology.
- **Lack of Energy Proportionality**: Current network hardware exhibits poor energy proportionality -- power consumption remains high even at low traffic utilization. Capacity upgrades driven by peak-demand provisioning produce step-function increases in baseline energy draw.
- **Load Shifting and Time Shifting**: Moving flexible workloads across time (toward low-carbon grid windows) or geography (toward lower-intensity regions) offers meaningful carbon reduction when paired with accurate grid-intensity signals.

### 2.3 Session 3: Improvements

Technical levers identified for protocol and system design:

- **Standardized Energy and Carbon Telemetry**: Operators need interoperable metrics and telemetry schemas to observe device power, link utilization, and carbon intensity consistently across multi-vendor deployments.
- **Routing Trade-Offs**: Carbon- or energy-aware routing must balance environmental gains against transport quality constraints such as packet delay variation/jitter (RFC 4689) and path stretch (RFC 7980).
- **Efficient Data Representations**: Compact binary encodings and multiplexed transports -- such as HTTP/2 (RFC 9113) and Concise Binary Object Representation (CBOR, RFC 8949) -- reduce serialization overhead, CPU cycles, and transmitted bytes compared to verbose text formats.
- **Conditional Multicast Gains**: Multicast can reduce duplicate transmission energy for high-fanout content, but gains are conditional on deployment topology, receiver density, and state-maintenance overhead.

### 2.4 Session 4: Next Steps and Organizational Actions

Concrete community outcomes documented in RFC 9547:

- **Mailing List and IAB Program**: Established the `e-impact@ietf.org` discussion list and the IAB `e-impact` program to coordinate sustainability work across areas.
- **Active Working/Research Group Venues**: Identified relevant ongoing efforts in the Network Management Research Group (NMRG), Operations and Management Area Working Group (OPSAWG), and Time-Variant Routing Working Group (TVRWG).
- **Low-Hanging Fruit**:
  - Improve hardware and protocol energy proportionality (sleep states, graceful rate adaptation).
  - Adopt compact, efficient wire formats and eliminate redundant polling/chatter.
  - Avoid energy-intensive proof-of-work crypto assets and non-fungible tokens (NFTs) where unnecessary.
  - Carry metadata enabling workload time-shifting and carbon-aware scheduling.

## 3. Architectural Implications for Protocol and System Implementations

Systems incorporating RFC 9547 guidance should consider the following design invariants:

1. **Telemetry Separation**: Separate raw energy measurements (joules/watts), utilization counters, and external grid carbon-intensity factors so downstream calculators can audit assumptions independently.
2. **Peak-Aware Capacity Planning**: Model step-function power increases when adding burst capacity, and evaluate traffic-shaping or time-shifting before provisioning idle headroom.
3. **Graceful Degradation Under Optimization**: Carbon-aware path selection must enforce explicit bounds on jitter (RFC 4689) and path stretch (RFC 7980) to avoid destabilizing latency-sensitive flows.

## 4. Security and Privacy Considerations

RFC 9547 highlights three distinct security and privacy dimensions:

- **Adversarial Telemetry Threat Model**: Sustainability metrics and carbon reporting must be treated as systems under threat; financial, regulatory, or reputational incentives can motivate tampering, spoofing, or selective misreporting of energy data.
- **Abuse of Optimization Controls (DoS Risk)**: Energy-saving mechanisms (such as putting links/nodes into sleep states or steering traffic dynamically) can be abused by attackers to trigger denial-of-service conditions, route flapping, or premature resource exhaustion.
- **Privacy Co-Benefits**: Minimizing unnecessary data transmission, telemetry bloat, and redundant tracking payloads can simultaneously lower energy consumption and improve end-user privacy.

## 5. IANA Considerations

RFC 9547 defines no IANA actions and registers no protocol parameters.

## 6. Verification and Conformance Notes

Because RFC 9547 is an Informational IAB workshop report without BCP 14 normative requirements, conformance is evaluated via architectural alignment:

- Confirm telemetry exports distinguish energy consumption from carbon intensity and preserve explicit units (`Mbps` vs `MBps`, `W`, `gCO2eq/kWh`).
- Confirm carbon-aware routing or scheduling policies authenticate telemetry inputs and enforce DoS/flap dampening bounds.
- Confirm binary wire encodings (e.g., CBOR RFC 8949, HTTP/2 RFC 9113) are preferred where serialization cost is material.

## 7. References

- RFC 9547: https://www.rfc-editor.org/info/rfc9547/
- RFC 4689 (Terminology for Benchmarking Network-Layer Traffic Control Mechanisms): https://www.rfc-editor.org/info/rfc4689/
- RFC 7980 (IS-IS Path Computation / Stretch Context): https://www.rfc-editor.org/info/rfc7980/
- RFC 8949 (CBOR): https://www.rfc-editor.org/info/rfc8949/
- RFC 9113 (HTTP/2): https://www.rfc-editor.org/info/rfc9113/

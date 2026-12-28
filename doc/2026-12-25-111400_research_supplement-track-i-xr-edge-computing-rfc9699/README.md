# Research Supplement: RFC 9699 -- XR Application on Edge Computing Infrastructure

- **Track / Cells**: Track I (`I892-I894`)
- **Batch**: `21513-b676` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9699: Use Case for an Extended Reality Application on Edge Computing Infrastructure](https://www.rfc-editor.org/info/rfc9699/) (DOI: [10.17487/RFC9699](https://doi.org/10.17487/RFC9699))
- **Publication Metadata**: December 2024 | Informational | MOPS WG (OPS Area) | Authors: R. Krishna, A. Rahman

## 1. Executive Scope

RFC 9699 examines how network operators can deploy proximate edge computing resources to operationalize mobile Extended Reality (XR -- encompassing AR, VR, and MR) applications across diverse device form factors (optical/video see-through HMDs, hand-held displays, and GNSS-equipped smartphones). Because real-time scene processing and high-resolution 3D rendering cause thermal throttling and rapid battery drain on mobile chipsets, computationally intensive stages must be offloaded to disaggregated, virtualized, and commoditized edge servers rather than remote multi-hop clouds.

## 2. XR Processing Pipeline and Situated Visualization (Section 2)

Using a multi-user historical tour use case (tourists at the Tower of London viewing overlaid 3D historical scenes), RFC 9699 decomposes scene processing into three sequential stages followed by rendering:

1. **Tracking**: Continuous 6-DoF pose estimation (3 translational axes, 3 rotational axes) of the user's head, eyes, and natural scene features.
2. **Real-World Model Acquisition**: Constructing scalable spatial representations via annotated point clouds (client-side SLAM paired with server-side localization), polygon meshes with texture mapping, or 2D/5D lightfields.
3. **Registration**: Geometric alignment, occlusion resolution between virtual and real objects, photometric alignment (brightness/color), global illumination, and optical artifact compensation (lens distortion, blur, noise).
4. **Situated Visualization**: Overlaying generated high-resolution video frames while suppressing visual interference and preserving temporal coherence as the user moves.

## 3. Motion-to-Photon Latency Budget and Heavy-Tailed Adaptation (Section 3)

- **Hard QoE Bound**: Motion-to-photon delay MUST stay at or below **20 ms** (and preferably **7-15 ms**) to prevent motion sickness.
- **Budget Split**: Display refresh and pixel switching alone consume **12-13 ms**, leaving only **7-8 ms** total for motion-sensor processing, graphics rendering, and device-to-edge RTT (motivating 3GPP URLLC targets of 0.1-1 ms on the radio hop).
- **Heavy-Tailed Workload Pitfalls**: Operational parameters (buffer occupancy, throughput, RTT, packet inter-arrival times, burst/idle durations) exhibit heavy-tailed distributions. Sample means converge slowly, variance/standard deviation become unreliable, and the "expectation paradox" plus event size/count mismatches degrade heuristic Adaptive Bitrate (ABR) controllers.

## 4. Network Traffic Profiles and Provisioning Metrics (Section 4)

XR traffic exhibits long-range dependence, self-similarity at millisecond/microsecond timescales, and multi-fractal burstiness that induces queuing jitter. Uplink data transfer dominates end-to-end latency, particularly when sparse visual features force extra frame uploads.

| Application Class (RFC 9699 Tables 1-2)               | Required Response Time   | Throughput / Data Capacity |
| ----------------------------------------------------- | ------------------------ | -------------------------- |
| Workflow annotation / video conferencing              | Standard interactive     | 1-2 Mbps                   |
| 3D visualization / two-way 3D telepresence            | Low latency              | 2-25 Mbps                  |
| Current-gen 4K / Next-gen 8K 90+ fps 360-degree video | Low latency              | 10-50 Mbps / 50-200 Mbps   |
| 6DoF video or point cloud (Tour use case)             | <= 20 ms (pref. 7-15 ms) | 200-1000 Mbps per user     |
| Indoor / localized outdoor navigation                 | < 20 ms                  | 50-200 Mbps                |
| Uncompressed 4K 120 fps HDR 10-bit remote assistance  | < 10 ms                  | > 7.5 Gbps                 |
| Cloud-based mobile XR (e.g., Live View)               | < 50 ms                  | 50-100 Mbps                |

## 5. Managed Edge Cloud Controls and Architecture Takeaways

- **Deterministic / QoS Transport**: Operators should pair managed edge cloud services (dynamic server placement, mobility handoff, energy management) with DetNet IP / IP-over-TSN (RFC 8939, RFC 9023), RAW (RFC 9450), DiffServ (RFC 2475), or RSVP (RFC 2210).
- **Linear Scaling Dimensioning**: Because multi-user XR demand scales linearly with concurrent headsets on an edge link, capacity models must budget worst-case heavy-tailed burst concurrency rather than Poisson averages.
- **Security Baseline**: RFC 9699 introduces no novel protocol attack vectors and points operators to distributed-system and cloud server security baselines (NIST SP 800-146, NIST SP 800-123, CWE Top 25).

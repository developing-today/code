# RFC 9845: Challenges and Opportunities in Management for Green Networking

- **Document**: [RFC 9845](https://www.rfc-editor.org/info/rfc9845/)
- **Status**: Informational (October 2025)
- **Stream / RG**: IRTF / Network Management Research Group (NMRG)
- **Authors**: A. Clemm (Ed.), C. Pignataro (Ed.), C. Westphal, L. Ciavaglia, J. Tantsura, M-P. Odini
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Energy Profile of Network Infrastructure

RFC 9845 surveys technical challenges, metrics, management abstractions, and research opportunities for reducing the energy consumption and carbon footprint of network infrastructure across four architectural vectors.

### 1.1 Non-Proportional Power Behavior

- Idle network equipment typically consumes **more than 50%** of its full-load power draw, with the data plane alone accounting for roughly **50%** of device power.
- Per-bit energy consumption behaves as a **step function**: high fixed cost for the first bit (keeping chassis, line cards, optics, and TCAM powered) and negligible incremental cost per additional bit.
- Because linear load reduction yields modest savings on always-on hardware, effective green management levers include:
  - **Burst-and-sleep**: Consolidating traffic into bursts to enter low-power sleep states.
  - **Spatial and temporal peak shaving**: Shifting traffic across links, data centers, or time windows to avoid power peaks and align with low-carbon energy availability.
  - **Rapid power-cycling and down-speeding**: Turning off unused ports/line cards or stepping down link rates when demand drops.

## 2. Four Green Networking Vectors

### 2.1 Equipment Level

- **Lifecycle and Embodied Carbon ("Emergy")**: Account for manufacturing, deployment, and disposal carbon alongside operational power; extending hardware lifecycle can outweigh marginal efficiency gains from premature replacement.
- **Granular Power Instrumentation**: Expose per-CPU, per-memory-bank, per-port, and per-line-card power telemetry rather than chassis-only totals.
- **Virtualized Attribution**: Attribute shared physical power accurately to virtual machines, containers, network slices, and tenants.
- **Standardized Ratings and Models**: Establish Energy Star / LEED-style equipment efficiency ratings and standardized YANG data models for power telemetry and energy-state control.

### 2.2 Protocol Level

- **Time-Variant Routing (TVR) Synergies**: Schedule predictable sleep/wake link transitions cleanly so routing protocols do not treat planned power-down events as unexpected failures.
- **Maximizing Minimum Link Utilization (to Idle Links)**: Pack traffic onto fewer active links so remaining links can sleep, balancing power savings against resilience and latency.
- **Burst Pacing vs. Flow Completion Time (FCT)**: Coordinate traffic pacing with sleep-capable hardware without severely degrading interactive FCT.
- **Non-Loss Congestion Signaling**: Use ECN, L4S, and Qualitative Communication to avoid wasteful retransmissions caused by tail-drop packet loss.
- **Overhead and Chattiness Reduction**: Apply header compression (such as ROHC), reduce redundant keepalives/heartbeats, and adopt lookup-efficient addressing to cut forwarding-plane energy.

### 2.3 Network Level

- **Carbon- and Pollution-Aware Routing**: Factor real-time regional energy mix (renewable vs. fossil intensity) into path selection and traffic engineering, not just raw Watts.
- **Path and Flow Carbon Accounting**: Attribute energy and carbon intensity per flow or service path for reporting and SLA/carbon-budget enforcement.
- **Localized Convergence**: Limit control-plane churn and route-recalculation blast radius when links transition between active and sleep states.
- **Topology Distribution**: Extend LSDB and BGP-LS advertisements to carry energy and carbon attributes for centralized PCE/SDN optimization.

### 2.4 Architecture Level

- **Compute, Storage, and Network Trade-Offs**: Evaluate total end-to-end energy across CDNs, Information-Centric Networking (ICN), edge/fog deployments, and hyperscale data centers (caching/edge placement saves transport energy but adds distributed idle hardware).
- **Hardware Offload**: Leverage Smart NICs and IPUs to offload packet processing and telemetry more efficiently than general-purpose host CPUs.

## 3. Security and IANA Considerations

- **Energy-Exhaustion Attacks**: Adversaries can craft traffic patterns (for example, low-rate keepalives or targeted route flaps) specifically to prevent links and devices from entering sleep states or to trigger expensive wake-up cycles.
- **Tampered Telemetry**: Forged power or carbon-intensity metrics can corrupt automated green control loops, causing suboptimal routing, congestion, or denial of service.
- **Side and Covert Channels**: Granular thermal, power-draw, and DRAM power telemetry can leak workload characteristics or be abused as covert channels across tenants.
- **IANA Considerations**: None (Informational IRTF document with no IANA registry actions).

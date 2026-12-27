# RFC 10054: CATS Problem Statement, Use Cases, and Requirements

- **RFC Number:** 10054
- **Title:** Computing-Aware Traffic Steering (CATS) Problem Statement, Use Cases, and Requirements
- **Status:** Informational (IETF Stream, with BCP 14 RFC 2119 / RFC 8174 requirements language)
- **Published:** October 2026
- **Authors:** K. Yao, L. M. Contreras, H. Shi, S. Zhang, Q. An
- **Working Group / Area:** Computing-Aware Traffic Steering (CATS) / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC10054`
- **Canonical URL:** `https://www.rfc-editor.org/info/rfc10054/`
- **Companion Document:** RFC 10053 (CATS Framework)

## 1. Problem Statement

Modern latency-sensitive and compute-intensive applications deploy replicas across multiple edge and central sites. Existing steering mechanisms -- application-layer ALTO (RFC 7285) or network-layer Anycast (RFC 4786) -- optimize primarily for connectivity metrics (hop count, distance, network RTT) and ignore real-time compute availability or specialized hardware (such as GPUs). As a result, the topologically closest site may be overloaded or lack required accelerators.

Additional dynamics include:

- **Diurnal and event-driven load shifts:** Users move between metro offices (high-capacity edge data centers) during work hours and residential/remote sites (limited edge capacity) at night or during concerts/festivals, requiring dynamic overflow steering back to underutilized sites.
- **Client mobility and stateful services:** While CATS is application-transparent at the network layer, mid-session re-steering of stateful services requires explicit application consent to avoid context inconsistency or session drops.
- **Scope:** Single-domain scenarios; specific orchestration and deployment placement policies remain outside CATS scope, though they share the underlying compute/network resource metrics.

## 2. Reference Use Cases

1. **Computing-Aware AR / VR (Section 4.2):**
   - Entry-level 8K 2D panoramic cloud VR (110-degree FOV) requires 40 Mbps bandwidth, `2.4E-5` packet loss, 8K H.265 decode + 2K H.264 encode, and a **20 ms motion-to-photon budget** broken down as: `1.5 ms` sensor/client + `7.9 ms` 144 Hz display + `5.5 ms` server render + `5.1 ms` network RTT.
   - Joint optimization example (9.4 ms fixed client delay): Site 1 (4 ms compute + 9 ms net = 22.4 ms), Site 2 (10 ms compute + 4 ms net = 23.4 ms), **Site 3 (5 ms compute + 5 ms net = 19.4 ms < 20 ms)**. Neither compute-only nor network-only selection meets the 20 ms SLA.
   - Distinguishes stateless base-asset rendering (any nearby site) from stateful per-client input rendering (sticky instance).
2. **Computing-Aware Intelligent Transportation (Section 4.3):**
   - High-throughput video/LiDAR processing and V2X Extended Electronic Horizon collision warnings.
   - Offloads delay-insensitive infotainment to lightly loaded distant sites while preserving local edge capacity for safety-critical assisted driving; faster vehicle speeds demand higher metric update frequencies and proactive context migration (when application-permitted).
3. **Computing-Aware Digital Twin (Section 4.4):**
   - Virtualized Programmable Logic Controllers (PLCs) and Industry 4.0 Asset Administration Shells hosted in edge clouds requiring high availability, bounded latency to avoid production-line faults, and low-latency access to decentralized storage (e.g., GAIA-X).
4. **Computing-Aware SD-WAN (Section 4.5):**
   - Extends MEF 70.2 SD-WAN overlays (branch CPE to cloud vCPE) with compute utilization and energy-cost/energy-mix metrics. Example: two identical WANs to 6-vCPU cloud instances at 50% vs. 20% load steer new branch clients to the 20%-loaded site.
5. **Distributed AI Inference and Training (Section 4.6):**
   - **Inference:** Separates prompt **prefilling** (compute/core bound) and sequential token **decoding** (KV-cache memory bound), plus optional "greener energy cost" tiers based on site energy mix.
   - **Federated / Distributed Training:** Steers gradient/training rounds across multi-site clusters using compute load, network transfer bounds, surplus renewable energy pricing, and storage I/O / checkpoint capacity.
6. **Appendix A -- Integrated Sensing and Communications (ISAC):**
   - Aligns with ETSI ISG ISAC WI #5; adds multi-point-to-point synchronized sensing-data convergence within strict arrival windows and per-node/flow privacy policies.

## 3. Normative Requirements (`R1` - `R21`)

### 3.1 Dynamic Instance Selection (Section 5.1)

- **R1:** MUST provide dynamic discovery and resolution mapping a valid `CS-ID` to one or more current service instance addresses using up-to-date system state.
- **R2:** MUST dynamically assess service instance availability based on up-to-date status metrics (health, load, reachability).

### 3.2 Metric Representation, Resource Model, and Stability (Section 5.2)

- **R3:** Implementations MUST agree on compute-oriented metrics and their representation across participating edges at both design time and runtime.
- **R4:** MUST define an information model (**Resource Model**) characterizing how metrics are abstracted from compute and network resources.
- **R5:** The Resource Model MUST be implementable in an interoperable manner across independent implementations.
- **R6:** The Resource Model MUST scale no worse than **linearly** in memory, energy, and processing with the number of CATS metrics and service instances.
- **R7:** MUST support staleness handling and refresh indicators so components know whether metric values are valid.
- **R8:** All CATS metric information MUST use a standardized encoding; unsupported metrics are ignored.
- **R9:** Components SHOULD support advertising or negotiating supported metric types and encodings.
- **R10:** Metric computation and usage MUST avoid introducing routing loops or path oscillations.

### 3.3 Metric Collection and Distribution (Section 5.3)

- **R11:** MUST provide mechanisms for metric collection and identify the responsible collecting entity.
- **R12:** MUST provide mechanisms to distribute metrics (e.g., BGP RFC 4760, GRASP RFC 8990, or REST APIs for centralized controllers, with optional hierarchical aggregation).
- **R13:** MUST continue operating (even sub-optimally) when metric updates are delayed or distribution fails.

### 3.4 Service Instance Affinity and Mobility (Section 5.4)

- **R14:** MUST maintain instance affinity for stateful sessions and transactions on a per-flow basis.
- **R15:** MUST avoid maintaining per-flow application-specific state inside network nodes to provide instance affinity.
- **R16:** SHOULD support service continuity under UE or service instance mobility (applicable to AR/VR, ITS, and AI in Table 1).

### 3.5 Confidentiality and Security Requirements (Sections 5.5 and 6)

- **R17:** MUST preserve confidentiality of the user-to-service-provider communication relation by minimizing user-relevant exposure while respecting regulatory requirements.
- **R18 (User Privacy):** User activity privacy MUST be preserved via anonymization; per-user behavior pattern tracking is prohibited.
- **R19 (Anti-Spoofing):** Service instances MUST be authenticated (digital signatures SHOULD be used), and `CS-ID` to instance address mapping results MUST be encrypted.
- **R20 (Metric Integrity):** Metric collection and distribution MUST use integrity checks and encryption, with secondary validation and traceability of abnormal metrics to prevent single-node false reporting and resource-exhaustion attacks.
- **R21 (Context Migration Security):** Cross-node context migration data MUST use end-to-end encryption accessible only to authorized target instances (e.g., AEAD), and migration instructions MUST carry integrity check codes.

## 4. Use-Case Correlation and IANA

- **Table 1 Correlation:** Requirements `R1`-`R15` and `R17` apply across all five core use cases (AR/VR, ITS, Digital Twin, SD-WAN, AI). Requirement `R16` (mobility continuity) is specifically marked for AR/VR, ITS, and AI.
- **IANA Considerations:** RFC 10054 defines no IANA actions.

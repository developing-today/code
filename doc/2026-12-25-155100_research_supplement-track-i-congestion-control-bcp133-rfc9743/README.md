# Research Supplement: Track I (I904-I906) -- RFC 9743 (BCP 133) Specifying New Congestion Control Algorithms

- Batch: 21513-b685 (`primary-producer-seat`)
- Story / Programme Refs: Refs #21513, Refs #18437, Refs #20785
- Primary Source: [RFC 9743 (BCP 133): Specifying New Congestion Control Algorithms](https://www.rfc-editor.org/info/rfc9743/) (M. Duke, Ed., G. Fairhurst, Ed., IETF CCWG, March 2025; obsoletes RFC 5033)
- Scope: Evaluation framework, document-status gates, controlled-environment scoping, and safety criteria for specifying and deploying congestion control algorithms across TCP, QUIC, SCTP, and real-time transports.

## 1. Key Specification Requirements and Architectural Shifts

RFC 9743 replaces RFC 5033 (2007) as BCP 133 to reflect a transport ecosystem that now spans TCP (RFC 9293), QUIC (RFC 9000/9002), SCTP (RFC 9260), and interactive real-time media (RMCAT, RFC 8836), as well as large-scale deployments of CUBIC (RFC 9438) and BBR outside initial IETF gating.

1. **Document-Status and Abstract Mandates (Section 3.2)**:
   - Proposals lacking empirical Internet-scale deployment data MUST seek Experimental status unless scoped exclusively to non-general (controlled) environments.
   - Experimental algorithms SHOULD NOT be deployed as defaults; they require active measurement and a kill-switch to deactivate upon pathological behavior.
   - Every IETF Stream RFC specification is REQUIRED to state in its Abstract whether IETF consensus considers the algorithm safe for Internet deployment AND to identify environments where deployment is not recommended (even if safe, due to poor user performance).
2. **Controlled Environments vs. Public Internet (Section 4)**:
   - Controlled environments (RFC 8799), such as data-center fabrics (< 2 ms RTT, bursty incast, switch-to-endpoint signaling), may isolate flows or share paths with Internet traffic. Proposals MUST specify external network-layer dependencies and analyze failure modes if traffic is bridged onto public Internet paths.
3. **Single-Algorithm Safety Criteria (Section 5.1)**:
   - **Congestion Collapse (5.1.1)**: Must pause sending above a drop threshold (RFC 3714) or implement full backoff (reducing to 1 packet/RTT, then exponential timer backoff under persistent congestion per RFC 8961).
   - **Bufferbloat (5.1.2)**: Explicitly added beyond RFC 2914; algorithms should avoid standing queues in deep FIFO buffers that inflate latency for interactive workloads.
   - **High Packet Loss (5.1.3)**: Must avoid sustained excessive packet loss (citing BBRv1 loss under buffers < 1.5x BDP when multiple flows share a bottleneck).
   - **Intra-Algorithm Fairness & Short Flows (5.1.4-5.1.5)**: MUST evaluate how short-lived flows in exponential slow start interact with long-lived steady-state flows and vice versa.
4. **Mixed-Algorithm Coexistence (Section 5.2)**:
   - MUST evaluate competition against standard IETF congestion controls (Reno RFC 5681, QUIC RFC 9002, CUBIC RFC 9438) and widely deployed non-standard algorithms, assessing capacity, latency, loss, and starvation (including total feedback loss / RTO backoff).
   - SHOULD evaluate coexistence with real-time congestion control (RFC 8836/8867/8868) without assuming DSCP queue isolation and without triggering RTP circuit breakers (RFC 8083) or network transport circuit breakers (RFC 8084).
5. **General-Use and Special-Case Path Matrix (Sections 6-7)**:
   - **Mandatory General-Use Baselines (Section 6)**: Tail-drop FIFO queues, tunnels/encapsulations (including nested ECN per RFC 9599), wired paths, and wireless paths (radio loss, variable capacity, link-layer ARQ jitter).
   - **Special Cases (Section 7)**: AQM disciplines (FQ-CoDel RFC 8290, PIE RFC 8033, L4S RFC 9332 and ECN-CE compliance), non-stationary minimum delay, constrained IoT nodes, high-BDP satellite paths, misbehaving/colluding nodes or middleboxes, extreme packet reordering (RFC 4653), transient rerouting/mobility events, and multipath failover vs. coupled concurrent multipath (preventing synchronized failover and shared-bottleneck starvation).

## 2. Design Takeaways for developing-today/code

- **Transport & Relay Evaluation Gates**: Any custom pacing, backpressure, or QUIC/relay congestion tuning in `id-sync` or hosted workers should adopt RFC 9743's Section 5-7 matrix: test tail-drop FIFO, FQ-CoDel/L4S ECN, wireless jitter, short-vs-long flow starvation, and total feedback-loss backoff before enabling by default.
- **Explicit Deployment Scope & Kill-Switches**: Experimental transport tuning MUST remain opt-in with runtime telemetry and an immediate deactivation toggle, documenting environments where it is unsafe or degraded.
- **Multipath & Tunnel Hygiene**: When bridging overlay tunnels or multi-path relays, track per-path congestion state independently, avoid synchronized failover storms, and verify nested ECN propagation.

# Research Supplement: RFC 8311 - Relaxing Restrictions on ECN Experimentation

- **Batch / Track**: `21513-b518` / Track B (`B688-B690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: D. Black, "Relaxing Restrictions on Explicit Congestion Notification (ECN) Experimentation", RFC 8311 (Proposed Standard), January 2018, https://www.rfc-editor.org/rfc/rfc8311

## 1. Purpose

RFC 3168 ("The Addition of Explicit Congestion Notification (ECN) to IP") originally imposed strict standards-track constraints on how endpoints and routers could use the two-bit IP ECN field: `ECT(0)` and `ECT(1)` were required to be treated identically (with `ECT(1)` reserved for the RFC 3540 ECN Nonce), and endpoints had to react to an ECN Congestion Experienced (`CE`) mark identically to a packet drop. RFC 8311 updates RFC 3168 and RFC 4774 to formally permit IETF-documented experiments that relax these rules.

## 2. Key Relaxations

1. **Reallocation of `ECT(1)` (Obsoleting RFC 3540)**:
   - Moves RFC 3540 (ECN Nonce) to Historic status and permits `ECT(1)` to be used as an experimental traffic classifier distinct from `ECT(0)`.
   - Directly enabled the L4S (Low Latency, Low Loss, Scalable Throughput) architecture (RFC 9330-9332), where `ECT(1)` identifies scalable congestion control traffic in dual-queue AQM routers.
2. **Non-Loss-Equivalent Sender Responses to `CE`**:
   - Allows experimental congestion controllers (such as Alternative Backoff with ECN [ABE, RFC 8511] or L4S/DCTCP-style scalable controllers) to apply smaller or proportional congestion-window reductions upon ECN-CE marks compared to packet loss, provided IETF experimental documentation addresses fairness and coexistence with Classic ECN traffic.
3. **ECN Marking on TCP Control Packets**:
   - Relaxes RFC 3168's prohibition against setting ECT on TCP control packets (such as SYN, pure ACKs, and window probes) for IETF-documented experiments (e.g., ECN++).

## 3. Safety Boundaries

RFC 8311 does not open ECN to arbitrary uncoordinated modifications: experiments MUST be documented as IETF Experimental RFCs, MUST preserve safe fallback upon packet loss, and MUST ensure that non-classic ECN responses do not starve Classic ECN (`ECT(0)`) or non-ECN flows sharing a bottleneck queue.

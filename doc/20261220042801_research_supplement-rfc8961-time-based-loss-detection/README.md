# Research Supplement: RFC 8961 (BCP 233) -- Requirements for Time-Based Loss Detection

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b426` / Track B / `B565-B567`
- Primary Source: https://www.rfc-editor.org/info/rfc8961/

## Overview

RFC 8961 / BCP 233 (M. Allman; November 2020) specifies protocol-agnostic
requirements for time-based loss detectors (retransmission timeout / RTO
mechanisms) used across unicast Internet transports (such as TCP, SCTP, QUIC,
and SIP). Time-based loss detection serves both reliable delivery and
congestion control, requiring a balance between avoiding spurious
retransmissions and bounding repair/congestion-response delay.

## Key Requirements

1. **Per-Path Independence**:
   - A sender communicating with distinct destinations (e.g., hosts B and C)
     needs independent time-based loss detector instances per path unless
     explicitly sharing state for the same path.
2. **Unambiguous Feedback Time (FT) Sampling**:
   - An RTO mechanism MUST NOT use ambiguous feedback-time samples (such as
     acknowledgments that could correspond to either an original transmission
     or a retransmission).
   - Non-data exchanges (keepalives, heartbeats, control frames) MAY supply FT
     samples if their latency characteristics mirror data exchanges.
3. **Exponential Backoff and Upper Bounds**:
   - Repeated timeouts MUST back off the retransmission timer to protect the
     network during persistent congestion.
   - Backoff SHOULD be cleared after either (a) successful transmission of
     non-retransmitted data or (b) an RTO interval elapsing without additional
     detected losses.
   - If a maximum RTO cap is configured, the maximum RTO MUST NOT be less than
     60 seconds (matching RFC 6298) unless a standardized mechanism proves the
     loss is non-congestion-related.

## Spec-Gen Takeaways

- Enforce Karn-style ambiguity filtering in transport RTT/RTO estimator specs
  so retransmitted packets never pollute baseline latency samples.
- Require `max_rto >= 60s` and exponential backoff invariants in custom UDP
  reliability protocol specifications.

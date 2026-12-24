# Research Supplement: IETF RFC 3708 -- Detecting Spurious Retransmissions with TCP DSACKs and SCTP Duplicate TSNs

- **Track / Slice**: Track B (B643-B645)
- **Batch**: `21513-b484` (`code-producer-seat`)
- **Base Commit**: `8526ff8eaa0512d7a334aac0209e6070480c1c89`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: E. Blanton and M. Allman, _Using TCP Duplicate Selective Acknowledgement (DSACKs) and Stream Control Transmission Protocol (SCTP) Duplicate Transmission Sequence Numbers (TSNs) to Detect Spurious Retransmissions_, IETF RFC 3708, Experimental, February 2004, DOI `10.17487/RFC3708` ([RFC Editor](https://www.rfc-editor.org/info/rfc3708/)); foundational DSACK format in RFC 2883 ([RFC Editor RFC 2883](https://www.rfc-editor.org/info/rfc2883/))

## 1. Problem: Spurious Retransmissions and Unnecessary Congestion Backoff

In TCP and SCTP, packet reordering beyond the duplicate-ACK threshold or sudden RTT spikes (common on wireless, mobile, or multi-path links) can trigger Fast Retransmit or a Retransmission Timeout (RTO) even though the original segment was merely delayed rather than dropped. When that happens, standard congestion control cuts `cwnd` and `ssthresh` unnecessarily.

RFC 3708 specifies an experimental sender-side algorithm that consumes **TCP DSACK** blocks (RFC 2883) or **SCTP Duplicate TSN** reports (RFC 2960) to detect when a loss-recovery event was spurious, enabling the sender to safely undo or adjust its congestion response.

## 2. Counting Duplicate Notifications and Disambiguation Algorithm

RFC 3708 structures detection around two mechanisms:

1. **Duplicate notification accounting (Section 2)**:
   - The sender tracks which segments (or TSNs) were retransmitted during a loss-recovery window and compares incoming DSACK / Duplicate TSN reports against that retransmission record.
   - **Rule A.4 (Network duplication vs. spurious retransmission)**: If an incoming DSACK reports a duplicate for a segment that the sender **never retransmitted**, the sender concludes that the **network itself duplicated** the segment rather than treating it as a spurious retransmission.
2. **Congestion / duplicate disambiguation (Section 3)**:
   - Only when duplicate notifications account for the retransmitted segments in the recovery episode -- confirming that the original transmissions arrived at the receiver -- does the sender classify the recovery event as **spurious**.
   - If some retransmitted segments do **not** generate duplicate notifications (indicating genuine packet loss occurred alongside reordering), the sender preserves its congestion-control backoff rather than falsely undoing it.

## 3. Comparison with Companion Spurious-Retransmission Mechanisms

| Mechanism                        | Primary Signal                                                        | Scope & Tradeoff                                                                                                                                                                                                         |
| -------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **RFC 3708 (DSACK / Dup TSN)**   | Receiver-reported duplicate sequence ranges (`RFC 2883` / `RFC 2960`) | Works for both spurious Fast Retransmits (reordering) and spurious RTOs; requires no TCP Timestamps option, but detection completes only after the retransmitted duplicate arrives and its DSACK returns (~1 RTT later). |
| **Eifel Detection (`RFC 3522`)** | TCP Timestamps option                                                 | Detects spurious retransmissions on the very first returning ACK, but requires TCP Timestamps on both endpoints and is vulnerable to timestamp-stripping middleboxes.                                                    |
| **F-RTO (`RFC 5682`)**           | Sender-only ACK progression after RTO                                 | Requires no receiver options at all, but applies specifically to spurious RTOs rather than Fast Retransmit reordering.                                                                                                   |

## 4. Transport and Telemetry Implications

For network-stack tuning and transport observability:

- **Distinguish reordering from congestion loss**: Tracking DSACK-confirmed spurious retransmissions alongside total retransmissions reveals whether throughput collapses are caused by multipath reordering/buffer delay spikes rather than true link saturation.
- **Avoid blind `cwnd` undo**: RFC 3708's conservative counting ensures senders do not undo congestion backoff when genuine drops occur in the same flight as delayed packets.

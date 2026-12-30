# Research Supplement: RFC 4015 -- The Eifel Response Algorithm for TCP

- **Track / Cells**: Track B (`B649-B651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: R. Ludwig and A. Gurtov, _The Eifel Response Algorithm for TCP_, RFC 4015 (Standards Track, TSVWG), February 2005, <https://www.rfc-editor.org/info/rfc4015/> (DOI: `10.17487/RFC4015`)
- **Related Standards**: RFC 3522 (_The Eifel Detection Algorithm for TCP_), RFC 3708 (_Using TCP Duplicate Selective Acknowledgement (DSACKs) and Stream Control Transmission Protocol (SCTP) Duplicate Transmission Sequence Numbers (TSNs) to Detect Spurious Retransmissions_), RFC 2581 (_TCP Congestion Control_), RFC 2861 (_TCP Congestion Window Validation_), RFC 2988 (_Computing TCP's Retransmission Timer_)

## 1. Executive Summary

RFC 4015 specifies the **Eifel Response Algorithm**, a sender-only TCP response mechanism invoked once a detection algorithm (such as Eifel Detection in RFC 3522 or DSACK-based detection in RFC 3708) determines that a retransmission was spurious. Rather than letting TCP needlessly execute go-back-N retransmissions and halve its congestion window (`cwnd`) and slow-start threshold (`ssthresh`) on a delay spike rather than genuine packet loss, the Eifel Response Algorithm restores saved congestion-control state, resumes transmission from the highest sequence number previously sent, and adapts the retransmission timeout (RTO) estimator so the same delay spike does not trigger repeated spurious timeouts.

## 2. Algorithm Steps (RFC 4015 Section 3)

RFC 4015 structures the response around state captured before entering loss recovery and actions taken immediately upon spurious-retransmission detection:

1. **Step 0 -- Storing Current Congestion-Control State (Section 3.2)**:
   - Before modifying `cwnd` and `ssthresh` upon entering loss recovery (either via retransmission timeout or fast retransmit), the sender saves `pipe_prev = max(FlightSize, ssthresh)` (bounded by congestion-control invariants) and records whether recovery was entered due to a timeout or duplicate ACKs.
   - Saving `pipe_prev` preserves the sender's pre-recovery estimate of the network pipe capacity without relying on an inflated or stale `cwnd`.
2. **Step 8 -- Suppressing Unnecessary Go-Back-N Retransmits (Section 3.3)**:
   - Once the retransmission is confirmed spurious, the sender resets `SND.NXT` to `SND.MAX` (the highest sequence number previously transmitted) when resuming transmission, preventing the sender from needlessly retransmitting segments that were merely delayed in flight.
3. **Step 9 -- Reversing Congestion-Control State (Section 3.4)**:
   - On a **spurious timeout** (when no subsequent loss has occurred), the sender restores `cwnd` and `ssthresh` from the saved `pipe_prev` (capping `cwnd` appropriately when only a single spurious timeout occurred versus repeated events) so throughput recovers immediately rather than spending multiple RTTs in slow start or congestion avoidance.
   - If the detection algorithm indicates a **late spurious detection** (e.g., via DSACK after a full RTT), RFC 4015 applies conservative restoration rules so the sender does not inject an excessive burst into the network.
4. **Step 10 -- Interworking with Congestion Window Validation (CWV, Section 3.5)**:
   - When Congestion Window Validation (RFC 2861) is enabled, RFC 4015 updates the `T_last` timestamp so CWV does not erroneously decay the restored `cwnd` immediately after a spurious timeout.
5. **Step 11 -- Adapting the Retransmission Timer (Section 3.6)**:
   - After a spurious timeout caused by a sudden RTT increase (common on cellular/wireless links or route changes), the sender updates `SRTT` and `RTTVAR` using the newly measured RTT sample (or resets the RTO estimator per RFC 2988 rules) so future RTO calculations reflect the elevated path delay and avoid oscillating into another spurious timeout.

## 3. Interaction with Loss Recovery and Security (Sections 4--5)

- **Dependence on Advanced Loss Recovery (Section 4)**: RFC 4015 emphasizes that reversing congestion-control state after a spurious timeout makes SACK-based or NewReno loss recovery critical; if real packet loss occurred in the same window as the delay spike, basic Reno recovery without SACK can suffer multiple timeouts.
- **Security Considerations (Section 5)**: An attacker who can forge or manipulate TCP timestamps or DSACK options could trick a sender into believing a legitimate congestion-induced retransmission was spurious, causing the sender to undo congestion-control backoff and contribute to congestion collapse. Deploying Eifel Response therefore assumes the detection signal (RFC 3522 timestamps or RFC 3708 DSACKs) is protected against off-path spoofing (e.g., via randomized initial sequence numbers and strict sequence-window checks).

## 4. Engineering Takeaways for `developing-today/code`

- **Separating Detection from Response**: Decoupling spurious-retransmission detection (RFC 3522 / RFC 3708) from state restoration (RFC 4015) provides a clean architecture for transport-layer state machines and retry schedulers: detectors emit a typed event (`SpuriousRetransmit`) while the response handler owns state snapshots (`pipe_prev`), cursor restoration (`SND.NXT <- SND.MAX`), and timer recalibration.
- **Burst Prevention**: Always pair state restoration with pacing or conservative flight-size caps so restoring `cwnd` after a delay spike does not cause self-inflicted queue overflow.

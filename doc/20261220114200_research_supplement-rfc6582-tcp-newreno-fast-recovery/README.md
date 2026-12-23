# Research Supplement: RFC 6582 -- The NewReno Modification to TCP's Fast Recovery Algorithm

- **Batch / Track / Cells**: `21513-b441` / Track B / `B586-B588`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - T. Henderson, S. Floyd, A. Gurtov, and Y. Nishida, "The NewReno Modification to TCP's Fast Recovery Algorithm", RFC 6582, IETF Proposed Standard (obsoletes RFC 3782), April 2012 (`https://www.rfc-editor.org/info/rfc6582/`)
  - Related specifications: RFC 5681 (TCP Congestion Control), RFC 3522 (Eifel Detection Algorithm), RFC 2582 / RFC 3782 (earlier NewReno revisions).

## 1. Problem: Multiple Packet Losses in One Window Without SACK

In classic TCP Reno Fast Recovery, any ACK advancing the cumulative acknowledgment number immediately exits Fast Recovery. When multiple segments are dropped from the same window of data and Selective Acknowledgments (SACK) are unavailable, Reno exits prematurely on the first partial ACK and often stalls until an expensive retransmission timeout (RTO).

NewReno (originally proposed by Janey Hoe and refined across RFC 2582, RFC 3782, and RFC 6582) records the highest sequence number transmitted upon entering Fast Recovery in a `recover` state variable and distinguishes **Full ACKs** from **Partial ACKs**.

## 2. Partial ACKs, Full ACKs, and the RFC 6582 Exit Fix

- **Partial ACK** (acknowledges new data, but _not_ all data up to and including `recover`): The sender stays in Fast Recovery, immediately retransmits the first unacknowledged segment, deflates `cwnd` by the amount of newly acknowledged data (plus one `SMSS` if at least one `SMSS` was acknowledged), and resets the retransmit timer on the first partial ACK.
- **Full ACK** (acknowledges all data up to and including `recover`): The sender exits Fast Recovery and sets `cwnd = min(ssthresh, max(FlightSize, SMSS) + SMSS)` (or `ssthresh`), correcting an RFC 3782 edge case where `FlightSize == 0` could collapse `cwnd` to `1 SMSS`.
- **Burst Avoidance**: Implementations should guard against sending a sudden burst of new segments upon leaving Fast Recovery when the resulting `cwnd` opens widely.

## 3. Avoiding Spurious Fast Retransmits After Timeouts

After an RTO, duplicate ACKs arriving from segments retransmitted during timeout recovery can falsely trigger Fast Retransmit. RFC 6582 standardizes the "Careful" variant (requiring the ACK to cover `recover` before re-entering Fast Recovery) and discusses ACK and Timestamp heuristics (noting timestamp heuristics can fail on spurious timeouts or arbitrary receiver echoing unless paired with mechanisms like Eifel, RFC 3522).

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.

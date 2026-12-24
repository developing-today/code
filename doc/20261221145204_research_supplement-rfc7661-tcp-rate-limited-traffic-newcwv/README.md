# RFC 7661: Updating TCP to Support Rate-Limited Traffic (NewCWV) Research Supplement

- **Batch**: `21513-b495` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B658-B660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 7661 -- Updating TCP to Support Rate-Limited Traffic](https://www.rfc-editor.org/info/rfc7661/) (G. Fairhurst, A. Sathiaseelan, R. Secchi, October 2015; Experimental; obsoletes RFC 2861)

## 1. Motivation & Relationship to RFC 2861

RFC 2861 (original CWV) halved `cwnd` once every Retransmission Timeout (RTO) whenever a TCP sender was idle or application-limited. Operational deployment showed this decay was too aggressive for modern variable-rate traffic (adaptive video streaming, persistent HTTP/2, and bursty interactive RPCs), causing unnecessary throughput collapses after short pauses.

**RFC 7661 (NewCWV)** obsoletes RFC 2861 with a sender-side-only modification that preserves `cwnd` across brief rate-limited periods while still protecting the network from unvalidated bursts when congestion actually occurs.

## 2. Core State Machine: Validated vs. Non-Validated Phases

NewCWV introduces the **`pipeACK`** variable -- measuring the largest volume of data recently acknowledged within a `pipeACK Sampling Period` (initialized to `undefined`, and NOT updated during TCP Fast Recovery) -- and partitions sender behavior into two phases:

- **Validated phase**: The sender is `cwnd`-limited (or `pipeACK >= cwnd / 2`), meaning `cwnd` reflects a fresh measurement of available path capacity. Standard RFC 5681 congestion control applies.
- **Non-validated phase**: Entered when the sender is rate-limited (`pipeACK < cwnd / 2`).
  1. **No unvalidated growth**: The sender MUST NOT increase `cwnd` while in the non-validated phase.
  2. **Non-Validated Period (NVP)**: Instead of decaying `cwnd` every RTO, NewCWV preserves `cwnd` across short idle/rate-limited intervals up to the NVP (recommended 5 minutes). If NVP expires without returning to the validated phase, `cwnd` is conservatively reduced toward `max(pipeACK, IW)`.
  3. **Conservative loss response**: If packet loss occurs during the non-validated phase, `cwnd` is reduced using `pipeACK` (and current `FlightSize`) rather than the stale, unvalidated `cwnd`, and `pipeACK` is reset to `undefined` after loss recovery completes.

## 3. Implementation & Modern Transport Context

- **Sender-side only**: Requires no TCP header options or receiver changes.
- **Measurement flexibility**: Section 4.5 provides reference algorithms for sampling `pipeACK` once per RTT, maintaining a sliding maximum over the sampling period, and detecting `cwnd`-limited vs. rate-limited conditions without requiring dedicated protocol timers.
- **Influence on QUIC & CCWG**: RFC 7661's `pipeACK` concept and rate-limited `cwnd`-increase guard directly informed subsequent IETF work in QUIC recovery and `draft-ietf-ccwg-ratelimited-increase`.

## 4. References

- Fairhurst, G., Sathiaseelan, A., & Secchi, R. (2015). _Updating TCP to Support Rate-Limited Traffic_ (RFC 7661). IETF. https://www.rfc-editor.org/info/rfc7661/
- DOI: https://doi.org/10.17487/RFC7661

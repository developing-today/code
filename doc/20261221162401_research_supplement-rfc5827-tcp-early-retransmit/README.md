# Research Supplement: RFC 5827 -- Early Retransmit for TCP and SCTP

- **Batch**: `21513-b498` (`code-producer-seat`, Track B `B661-B663`)
- **Primary Source**: M. Allman, K. Avrachenkov, U. Ayesta, J. Blanton, P. Hurtig, _Early Retransmit for TCP and Stream Control Transmission Protocol (SCTP)_, IETF RFC 5827, Experimental, April 2010 ([RFC Editor](https://www.rfc-editor.org/info/rfc5827/)).
- **Related Standards**: RFC 5681 (TCP Congestion Control), RFC 3522 (Eifel Detection Algorithm), RFC 3782 (NewReno), RFC 3042 (Limited Transmit).

## 1. Problem Statement and Motivation

Standard TCP fast retransmit (RFC 5681) requires receiving `DupThresh = 3` duplicate acknowledgments before retransmitting a presumed lost segment. When the sender's outstanding window (`FlightSize` or `ownd`) is small -- fewer than four segments in flight, common in short web flows, interactive RPCs, or tail packets of a burst -- losing a segment can leave fewer than three subsequent segments available to trigger duplicate ACKs. Without a lower threshold, the sender stalls until the Retransmission Timeout (RTO) expires, adding hundreds of milliseconds or seconds of tail latency.

RFC 5827 defines **Early Retransmit (ER)**, an experimental mechanism that dynamically lowers the duplicate ACK threshold when the number of outstanding segments is small and no previously unsent data is available to transmit (or the advertised window prevents sending new data).

## 2. Core Algorithm and Preconditions

Early Retransmit applies only when both of the following conditions hold:

1. The amount of outstanding data is less than four segments (`ownd < 4 * SMSS` in bytes, or fewer than 4 segments in flight).
2. Either there is no unsent data ready for transmission, or the receiver's advertised window prevents transmitting new segments. (If new data can be sent, Limited Transmit per RFC 3042 should be used first to elicit additional ACKs.)

RFC 5827 specifies two variants and explicitly leaves the choice to the implementer:

### 2.1 Byte-Based Early Retransmit (Section 3.1)

Let `ownd` be the number of outstanding bytes (conceptually aligned with `FlightSize` in RFC 5681). When `ownd < 4 * SMSS` and no new data can be sent, the sender lowers the duplicate ACK threshold to:

```text
ER_thresh = ceil(ownd / SMSS) - 1
```

In SCTP, message sizes must be converted to bytes to apply the byte-based variant.

### 2.2 Segment-Based Early Retransmit (Section 3.2)

Let `oseg` be the number of outstanding segments (or SCTP chunks). When `oseg < 4` and no new data can be sent, the sender lowers the threshold to:

```text
ER_thresh = oseg - 1
```

For example, with 3 segments in flight (`S1`, `S2`, `S3`), if `S1` is lost, `S2` and `S3` elicit 2 duplicate ACKs (`ER_thresh = 2`), triggering fast retransmit without waiting for an RTO. With 2 segments in flight (`S1`, `S2`), a single duplicate ACK from `S2` (`ER_thresh = 1`) triggers retransmission of `S1`.

## 3. Protocol Interactions and Trade-Offs

### 3.1 SACK vs. Non-SACK Operation (Section 4.1)

Early Retransmit operates both with and without Selective Acknowledgments (SACK). In a 3-segment flight where `S1` is dropped, `S2` and `S3` both generate duplicate ACKs covering `S1`, allowing the sender to trigger ER regardless of SACK negotiation (assuming no ACK loss). With SACK, the sender can further verify that distinct out-of-order segments have arrived at the receiver.

### 3.2 Segment Reordering Sensitivity (Section 4.2)

Lowering `DupThresh` below 3 reduces robustness against network packet reordering. If a network path reorders two adjacent segments when `ER_thresh = 1`, the sender will trigger a spurious fast retransmit and unnecessarily halve `cwnd`. RFC 5827 Section 4.2 and Appendix A highlight mitigations:

- **Spurious retransmit detection**: Pairing ER with Eifel detection (RFC 3522) or DSACK to detect and undo unnecessary congestion window reductions.
- **Delayed ER / TLP evolution**: Delaying the early retransmit by a small fraction of RTT (later adopted in Linux TCP via `tcp_early_retrans` and superseded/complemented by Tail Loss Probe and RACK-TLP in RFC 8985) to absorb minor reordering while still beating a full RTO.
- **Dynamic curtailment**: Disabling or raising the ER threshold on connections that observe persistent reordering.

### 3.3 Security Considerations (Section 6)

RFC 5827 inherits the security considerations of RFC 5681 and identifies no new protocol vulnerabilities introduced specifically by Early Retransmit. Because ER only reduces the duplicate ACK count for already-small flights, an off-path attacker still faces the same sequence-number and ACK-spoofing barriers as in standard TCP.

## 4. Implementation and Systems Engineering Relevance

- **RPC and microservice tail latency**: Small request/response exchanges (1-3 MSS) disproportionately suffer RTO stalls on single-packet drops; ER directly targets this regime.
- **Modern Linux and QUIC lineage**: RFC 5827 informed Linux's `net.ipv4.tcp_early_retrans` sysctl and laid conceptual groundwork for time-based loss recovery (RACK-TLP, RFC 8985) and QUIC's packet-threshold plus time-threshold loss detection (RFC 9002).
- **Telemetry checklist**: When evaluating ER behavior in production, track `TCPLossProbes`, `TCPFastRetrans`, `TCPSpuriousRtxHostQueues`, and DSACK undo counters alongside p99 RPC latency.

## 5. References

1. M. Allman et al., _RFC 5827: Early Retransmit for TCP and Stream Control Transmission Protocol (SCTP)_, April 2010: https://www.rfc-editor.org/info/rfc5827/
2. M. Allman, V. Paxson, E. Blanton, _RFC 5681: TCP Congestion Control_, September 2009: https://www.rfc-editor.org/info/rfc5681/
3. R. Ludwig, M. Meyer, _RFC 3522: The Eifel Detection Algorithm for TCP_, April 2003: https://www.rfc-editor.org/info/rfc3522/

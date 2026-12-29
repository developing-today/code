# RFC 9937: Proportional Rate Reduction (PRR)

- **RFC:** [RFC 9937](https://www.rfc-editor.org/info/rfc9937/)
- **Title:** Proportional Rate Reduction (PRR)
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** TCPM WG / Web and Internet Transport Area (WIT)
- **Published:** December 2025
- **Authors:** M. Mathis, N. Cardwell, Y. Cheng, N. Dukkipati (Google)
- **DOI:** `10.17487/RFC9937`
- **Obsoletes:** RFC 6937
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9937 standardizes **Proportional Rate Reduction (PRR)** on the IETF Standards Track, obsoleting the Experimental specification in RFC 6937. PRR regulates a transport sender's transmission rate during fast recovery (and single-RTT ECN congestion reductions) so that bytes in flight (`inflight`) smoothly converge to `ssthresh` while preserving the ACK self-clock.

PRR applies to cwnd-based congestion control algorithms such as Reno (RFC 5681) and CUBIC (RFC 9438). It is RECOMMENDED alongside RACK-TLP (RFC 8985) and operates both with SACK (RFC 2018) and without SACK.

## 2. Key Changes from RFC 6937 (Section 4)

1. **`SafeACK` Adaptive Heuristic:** Replaces static configuration between PRR-CRB (Conservative Reduction Bound) and PRR-SSRB (Slow Start Reduction Bound). PRR defaults to strict packet-conserving PRR-CRB (Strong Packet Conservation Bound, Appendix A) and enables PRR-SSRB (+1 `SMSS` per ACK) only when `SafeACK` is true (`SND.UNA` advances and no further loss is indicated). This is especially important under token-bucket traffic policers.
2. **Non-SACK Support:** Explicitly supports connections without SACK and applies `min(RecoverFS, ...)` clamping to mitigate extraneous duplicate-ACK inflation attacks (Savage99).
3. **Pre-Recovery SACK Accounting:** Initializes `RecoverFS` by subtracting bytes already SACKed in the scoreboard prior to entering recovery, while adding newly SACKed and newly cumulatively ACKed bytes.
4. **Forced First Fast Retransmit:** If `prr_out == 0` and `SndCnt == 0` upon entering recovery, sets `SndCnt = SMSS` (once per recovery episode) to keep the ACK clock running and prevent avoidable RTOs.
5. **Recovery Exit Update (Section 6.4):** Sets `cwnd = ssthresh` when the PRR episode completes; packet pacing is RECOMMENDED to avoid exit bursts.

## 3. Core Algorithm (Sections 6.1 - 6.4)

### 3.1 Initialization (Entering Recovery)

```text
ssthresh = CongCtrlAlg()
prr_delivered = 0
prr_out = 0
RecoverFS = SND.NXT - SND.UNA - prior_SACKed + newly_SACKed + newly_cum_ACKed
```

### 3.2 Per-ACK Processing

```text
if DeliveredData == 0:
    return

prr_delivered += DeliveredData

if inflight > ssthresh:
    out = DIV_ROUND_UP(prr_delivered * ssthresh, RecoverFS)
    SndCnt = out - prr_out
else:
    SndCnt = MAX(prr_delivered - prr_out, DeliveredData)
    if SafeACK:
        SndCnt += SMSS
    SndCnt = MIN(ssthresh - inflight, SndCnt)

if prr_out == 0 and SndCnt == 0:
    SndCnt = SMSS

cwnd = inflight + SndCnt
```

### 3.3 Per-Transmission and Exit

- On each data transmission during recovery: `prr_out += data_sent`.
- Upon exiting recovery: `cwnd = ssthresh`.

## 4. Operational, Security, and IANA Considerations

- **Deployment:** Sender-only modification requiring no wire-format changes or receiver cooperation, enabling incremental deployment.
- **ACK-Splitting Attacks (Section 12):** Implementations MUST track delivered data in bytes rather than segment counts; counting segments makes PRR vulnerable to ACK-splitting attacks that artificially inflate `prr_delivered` and `SndCnt`.
- **IANA Considerations (Section 13):** This document has no IANA actions.

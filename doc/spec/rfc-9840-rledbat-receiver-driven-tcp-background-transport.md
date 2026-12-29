# RFC 9840: rLEDBAT: Receiver-Driven Low Extra Delay Background Transport for TCP

- **Document:** RFC 9840 (Experimental, IRTF Internet Congestion Control Research Group -- ICCRG)
- **Authors:** M. Bagnulo, A. Garcia-Martinez (Universidad Carlos III de Madrid), G. Montenegro, P. Balasubramanian (Confluent)
- **Published:** September 2025
- **DOI:** `10.17487/RFC9840`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9840/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Motivation

RFC 9840 specifies **receiver-driven Low Extra Delay Background Transport (rLEDBAT)**, a set of TCP receiver mechanisms that execute a less-than-best-effort (LBE) delay-based congestion control algorithm (such as LEDBAT from RFC 6817 or LEDBAT++) at the **receiver** without requiring any rLEDBAT-specific modifications to the TCP sender.

Key deployment scenarios enabled by receiver-driven LBE control:

1. **CDNs and distributed downloads:** Client software (e.g., OS updaters) can enforce LBE background priority even when files are served by CDN surrogates running standard TCP congestion control (e.g., CUBIC, RFC 9438).
2. **Proxies and middleboxes:** Mobile, enterprise, and satellite Performance Enhancing Proxies (PEPs) terminate TCP and strip sender-side LBE behavior; rLEDBAT lets clients apply LBE on the proxy-to-client leg.
3. **Downlink receiver preferences:** Mobile and eyeball hosts whose downlink access link is the bottleneck can keep interactive video/real-time streams on standard TCP/UDP while throttling concurrent background downloads.

### 1.1 Sender Prerequisites

The sender remains an unmodified standard-TCP implementation that:

- MUST implement TCP per RFC 9293.
- MUST implement the TCP Timestamps (TS) option per RFC 7323.
- Uses standard best-effort congestion control (e.g., CUBIC or NewReno).

Because the sender computes `SND.WND = min(cwnd, RCV.WND)` and the rLEDBAT receiver sets `RCV.WND = min(RLWND, fcwnd)`, the effective sending window is:

```text
SND.WND = min(cwnd, RLWND, fcwnd)
```

Thus, an rLEDBAT flow can never be more aggressive than standard TCP.

## 2. Core Receiver Mechanisms

rLEDBAT consists of three building blocks feeding and applying an external LBE congestion controller (SHOULD be LEDBAT or LEDBAT++, MAY be another LBE algorithm):

1. **Receive Window (`RCV.WND`) Control**
2. **Delay Measurement (RTT or One-Way Delay)**
3. **Packet Loss and Retransmission Detection**

### 2.1 Controlling the Receive Window

- `fcwnd`: flow-control receive window computed per RFC 9293.
- `RLWND`: congestion window computed by the receiver's LBE algorithm (initialized to its maximum value so connection startup is governed by `fcwnd` and sender slow start).
- **Normative rule:** The receiver MUST NOT set `RCV.WND > fcwnd` and SHOULD set `RCV.WND = min(RLWND, fcwnd)`.

#### Avoiding Window Shrinking

- Directly advertising a reduced `RLWND` can shrink the right edge of the receive window, which RFC 9293 discourages.
- The rLEDBAT receiver SHOULD NOT shrink the receive window.
- To reduce `RCV.WND` safely, the receiver MUST only reduce `RCV.WND` by at most the number of newly received data bytes (`ackedBytes`) per packet, progressively draining up to one RTT until `RCV.WND` reaches `RLWND`. This aligns with LEDBAT/LEDBAT++, which perform at most one multiplicative decrease per RTT.

#### Window Scale (WS) Option Constraint

- RFC 7323 allows WS shift counts `0..14`. For ~1500-byte MSS, `WS` values `0..11` keep granularity at or below ~1 MSS (`2^11 = 2048` bytes).
- Values `12..14` coarsen control (at `WS = 14`, one window unit is ~10 MSS).
- The rLEDBAT client SHOULD advertise a **WS option value lower than 12** (independent of the server's WS value).

### 2.2 Measuring Queuing Delay

#### Option A: RTT Estimation (LEDBAT++)

- Client MUST enable the TCP Timestamps (TS) option (RFC 7323) and match outgoing `TSval` values against incoming `TSecr` values, enabling RTT measurement even on pure-receiver flows sending no data.
- Because multiple packets may share a `TSval`, RTT MUST be computed from the **first** sent packet with a given `TSval` to the **first** received packet echoing that `TSecr`; repeated timestamps SHOULD NOT be used.
- `baseRTT` (`RTTb`) is the minimum observed RTT over a lookback window (e.g., `N = 180` seconds); `filteredRTT` (`RTTc`) is filtered over recent samples (e.g., minimum of last `K = 4` samples); queuing delay `qd = filteredRTT - baseRTT`.
- **Reverse-path sensitivity:** RTT includes reverse-path queuing delay, making rLEDBAT even more conservative under reverse congestion.
- **Pure-ACK inflation mitigation:** When measuring RTT via pure ACKs, the receiver SHOULD discard outliers (e.g., MIN filter) and SHOULD discard RTT samples whose `TSval` was sent in a pure ACK that reduced `RCV.WND`.
- **Delayed-ACK inflation mitigation:** When measuring RTT using data sent by the rLEDBAT host matched to pure ACKs (which RFC 9293 may delay up to 500 ms), the receiver MAY discard those samples or rely on a MIN filter.

#### Option B: One-Way Delay Estimation (LEDBAT)

- Receiver subtracts incoming packet `TSval` from local arrival time; static clock offset cancels out in `current_delay - base_delay`.
- Receiver must discover sender TS clock units and compensate for clock skew (untrained clocks exhibit ~100-200 ppm skew; 100 ppm causes 6 ms/min drift).
- To avoid LEDBAT's own rate adjustments distorting skew estimation, the receiver can force periodic slowdowns (reducing `RCV.WND` to a few packets) and refine unit/skew estimates over progressively longer intervals.

### 2.3 Detecting Packet Loss and Retransmissions

Track `RCV.HGH` (highest received byte sequence number) and `TSV.HGH` (the `TSval` of the segment carrying `RCV.HGH`). For each newly received segment with `(SEG.SEQ, TSV.SEQ)`:

- If `SEG.SEQ < RCV.HGH` and `TSV.SEQ > TSV.HGH`, the segment was generated later than a higher-sequence segment already received and is therefore a **retransmission** (indicating packet loss -> trigger `DecreaseWindow(RLWND)` at most once per RTT).
- **Limitation (tail drops):** If the entire window tail is lost, sequence/timestamp inversion does not occur; rLEDBAT does not detect the loss, but the sender's TCP congestion controller reacts (typically dropping `cwnd` to 1 MSS) and temporarily takes over rate control.

## 3. Reference Receiver Pseudocode (Appendix A)

- **On packet receipt (`receivePacket()`):**
  1. Match `receivedTSecr` against first matching `TSval` in `sendList` to compute `receivedRTT`; insert into `RTTlist`.
  2. Compute `filteredRTT = minLastKMeasures(RTTlist, K=4)`, `baseRTT = minLastNSeconds(RTTlist, N=180)`, and `qd = filteredRTT - baseRTT`.
  3. Accumulate `ackedBytes += receiveBytes`.
  4. If retransmission detected, call `RLWND = DecreaseWindow(RLWND)` (once per RTT).
  5. If `qd < T` (target delay), call `RLWND = IncreaseWindow(RLWND, ackedBytes)`; else `RLWND = DecreaseWindow(RLWND)`.
- **On packet send (`SENDPACKET`):**
  1. Bound any decrease of `RLWND` relative to `RLWNDPrevious` by `ackedBytes` so the advertised window never shrinks.
  2. Reset `ackedBytes = 0` and advertise `min(RLWND, fcwnd)` in `RCV.WND`.

## 4. Experiment Status and Known Deployments

Open experimental questions (Section 5):

- Interaction between receiver LBE (`RLWND`) and sender congestion controllers (CUBIC, BBR, LEDBAT++).
- Interaction with AQM schemes (CoDel, PIE, L4S).
- Safe state resumption after idle periods with stale delay baselines.

Production and open-source implementations cited in RFC 9840:

- Microsoft Windows Server 2022 (since September 2022) and Windows 11 22H2 (since October 2023), deployed across BITS, Delivery Optimization (Windows Update, Windows Store, Xbox), OneDrive, Windows Error Reporting, SCCM, Windows Media Player, and Microsoft Office.
- Apple macOS and iOS (since 2021).
- Open-source Linux kernel module (`rledbat_module`, 2022) and `ns-3` simulation module (2020).

## 5. Security and IANA Considerations

- **Security:** Relies solely on standard TCP `RCV.WND` and Timestamps. An on-path attacker can already starve a TCP flow by rewriting `RCV.WND`; rLEDBAT adds two indirect starvation vectors: (1) artificially delaying packets or modifying timestamps to inflate estimated queuing delay, and (2) injecting/replaying an old in-connection segment (matching 4-tuple and valid sequence number) to trigger false retransmission detection and multiplicative window decrease.
- **IANA:** RFC 9840 defines no IANA actions.

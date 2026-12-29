# Track H (H934-H936): rLEDBAT Receiver-Driven LBE Congestion Control (RFC 9840)

- **Source**: [RFC 9840](https://www.rfc-editor.org/info/rfc9840/) (Experimental, September 2025, IRTF ICCRG; M. Bagnulo, A. Garcia-Martinez, G. Montenegro, P. Balasubramanian)
- **Batch / Seat**: `21513-b707` / `primary-producer-seat`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Architecture & Sender Compatibility

rLEDBAT enables a TCP receiver to run a less-than-best-effort (LBE) delay-based congestion control algorithm (SHOULD use LEDBAT `RFC 6817` or LEDBAT++) against an unmodified standard-TCP sender (`RFC 9293` + TCP Timestamps `RFC 7323` + standard CC such as CUBIC `RFC 9438` or NewReno). It unlocks LBE behavior for CDN downloads, proxy/PEP-terminated links, and receiver-side downlink prioritization without sender changes.

- **Effective Sender Window**: `SND.WND = min(cwnd, RLWND, fcwnd)`. Because `RCV.WND` MUST NOT exceed `fcwnd` and SHOULD equal `min(RLWND, fcwnd)`, an rLEDBAT flow is never more aggressive than standard TCP.
- **No Window Shrinking (`RFC 9293`)**: When `RLWND` decreases, the receiver MUST only reduce advertised `RCV.WND` by at most the number of bytes received in incoming data segments (`ackedBytes`), draining down to the target within at most 1 RTT.
- **Window Scale (`WS`) Bound**: Clients SHOULD negotiate `WS < 12` (0..11 gives <= ~1 MSS granularity for 1500B MSS; `WS = 14` steps by ~10 MSS and coarsens control).

## Delay Measurement & Retransmission Detection

- **RTT Estimation (LEDBAT++)**: Client MUST enable TCP Timestamps (`RFC 7323`) and match outgoing `TSval` against incoming `TSecr`. When multiple packets share a `TSval`, RTT MUST be computed strictly from the first sent packet with that `TSval` to the first received packet carrying that `TSecr`. Receivers SHOULD apply outlier-filtering (e.g., MIN over last `K=4` samples against `N=180s` base RTT) and discard pure-ACK RTT samples taken during receive-window reduction phases (and MAY discard data-to-delayed-ACK samples, which add up to 500 ms).
- **One-Way Delay Estimation (LEDBAT)**: Cancels constant clock offset via `current_owd - base_owd`, but requires discovering remote `TSval` units and compensating for clock skew (typically 100-200 ppm; 100 ppm causes 6 ms/min drift) via periodic slowdowns.
- **Loss / Retransmission Detection**: Track highest received sequence `RCV.HGH` and its timestamp `TSV.HGH`. If a newly received segment has `SEG.SEQ < RCV.HGH` and `TSV.SEQ > TSV.HGH`, it is a retransmission, triggering at most one multiplicative decrease per RTT. Tail-window losses cannot be detected by the receiver and fall back to sender-side RTO/CC.

## Experiment & Security Notes

- **Experimental Focus**: Interactions with CUBIC/BBR/LEDBAT++, AQM (CoDel, PIE, L4S), and post-idle resumption. Deployed across Windows 11 22H2+, Windows Server 2022, macOS/iOS, Linux `rledbat_module`, and ns-3.
- **Security**: On-path delay/timestamp manipulation or injecting old sequence numbers to trigger false retransmission detection can throttle the flow. No IANA actions.

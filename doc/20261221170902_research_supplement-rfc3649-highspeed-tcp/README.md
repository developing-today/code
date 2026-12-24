# Research Supplement: RFC 3649 -- HighSpeed TCP for Large Congestion Windows

- **Batch**: `21513-b500` (`code-producer-seat`, Track B `B664-B666`)
- **Primary Source**: S. Floyd, _HighSpeed TCP for Large Congestion Windows_, IETF RFC 3649, Experimental, December 2003 ([RFC Editor TCP Subject Index](https://www.rfc-editor.org/subjects/tcp/), [RFC 3649 Text](https://ftp.kaist.ac.kr/rfc/rfc3649.txt.pdf)).
- **Related Standards**: RFC 5681 (TCP Congestion Control), RFC 8312 / RFC 9438 (CUBIC for Fast Long-Distance Networks).

## 1. The Standard TCP Scaling Bottleneck (Sections 1-2)

Under Standard TCP congestion avoidance (AIMD with `a = 1`, `b = 0.5`), steady-state average congestion window `w` as a function of packet loss rate `p` is approximately:

```text
w ~= 1.2 / sqrt(p)
```

For high-bandwidth, high-delay ("long fat network") paths -- for example, 10 Gbps with 1500-byte packets and a 100 ms RTT -- sustaining line rate requires an average congestion window of roughly 83,333 packets, which under Standard TCP demands a packet drop rate below `2 * 10^-10` (roughly one loss event every 1.6 hours). That loss-rate requirement is unrealistic on real optical and routed paths, capping single-flow Standard TCP throughput far below link capacity.

## 2. HighSpeed TCP Response Function and AIMD Parameters

RFC 3649 modifies TCP's congestion avoidance increase and decrease rules **only** when the congestion window exceeds a threshold `Low_Window` (default `38` packets), preserving identical behavior to Standard TCP in low-window, higher-loss environments:

- **Per-ACK increase**: `w <- w + a(w) / w`
- **Per-congestion-event decrease**: `w <- (1 - b(w)) * w`

For `w <= Low_Window`, HighSpeed TCP uses Standard TCP parameters `a(w) = 1` and `b(w) = 0.5`.

For `w > Low_Window`, `a(w)` increases above `1` and `b(w)` decreases below `0.5` (down to `High_Decrease = 0.1` at `High_Window = 83,000` packets with target loss rate `High_P = 10^-7`). On a log-log plot of window vs. loss rate, the HighSpeed response function forms a straight line connecting `(Low_Window, Low_P)` to `(High_Window, High_P)`.

Intuitively, RFC 3649 notes that HighSpeed TCP behaves similarly to `N` parallel Standard TCP flows where `N` starts at `1` at `Low_Window` and grows with `w`, achieving high throughput without requiring applications to open dozens of parallel sockets.

## 3. Fairness, Convergence, and Deployment Properties

- **Low-window TCP friendliness**: Because HighSpeed TCP diverges from Standard TCP only above `Low_Window = 38` segments (corresponding to drop rates below `Low_P ~= 1.5 * 10^-3`), it behaves identically to Standard TCP on congested, moderate-bandwidth links.
- **High-window trade-off**: On very low-loss, high-BDP pipes (e.g., `p = 10^-6`), a HighSpeed TCP flow intentionally claims substantially more bandwidth (e.g., ~10x) than a single competing Standard TCP flow, because Standard TCP itself cannot utilize the pipe.
- **Faster convergence**: Because `a(w)` grows with `w`, HighSpeed TCP recovers from congestion events and converges toward fairness much faster than Standard TCP's +1 MSS per RTT linear ramp.
- **Limited Slow-Start companion**: RFC 3649 also highlights the need to reach large windows safely during slow-start without massive burst drops (addressed alongside Limited Slow-Start, RFC 3742).

## 4. Historical Lineage

HighSpeed TCP was one of the foundational experimental designs in the IETF's high-BDP congestion control era, directly informing subsequent algorithms including BIC, CUBIC (RFC 8312 / RFC 9438), and modern rate-based schemes such as BBR. Its lookup-table formulation of `(w, a(w), b(w))` also demonstrated how to implement non-linear AIMD curves efficiently in kernel integer arithmetic (`tcp_highspeed.c` in Linux).

## 5. References

1. S. Floyd, _RFC 3649: HighSpeed TCP for Large Congestion Windows_, December 2003: https://www.rfc-editor.org/subjects/tcp/
2. _RFC 3649 Full Text Mirror_: https://ftp.kaist.ac.kr/rfc/rfc3649.txt.pdf

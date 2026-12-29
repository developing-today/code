# Research Supplement: RFC 5348 -- TCP Friendly Rate Control (TFRC)

- **Batch / Cell**: `21513-b504` / Track B (`B670-B672`)
- **Primary Reference**: RFC 5348 -- TCP Friendly Rate Control (TFRC): Protocol Specification, S. Floyd, M. Handley, J. Padhye, J. Widmer, September 2008 (`https://datatracker.ietf.org/doc/html/rfc5348`, obsoletes RFC 3448)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Design Goals

Standard TCP congestion control (AIMD) halves its sending rate on every packet loss event, producing sawtooth throughput oscillations that degrade real-time streaming media, telephony, and interactive video. **TFRC** is an equation-based, unicast congestion control mechanism (also used as DCCP CCID 3, RFC 4342) designed to:

- Maintain a **smoother sending rate** than TCP over short timescales.
- Remain **reasonably fair ("TCP-friendly")** when competing with standard TCP flows on the same bottleneck link over medium-to-long timescales.

## 2. The TCP Throughput Equation (Section 3.1)

When loss events have been observed (`p > 0`), the TFRC sender computes its allowed sending rate `X_Bps` (bytes/second) from the Padhye TCP response function:

```text
                       s
X_Bps = -----------------------------------------------------------
        R * sqrt(2*b*p/3) + (t_RTO * (3*sqrt(3*b*p/8) * p * (1 + 32*p^2)))
```

Where:

- `s`: segment size in bytes (fixed or tracked mean packet size).
- `R`: smoothed round-trip time (RTT) in seconds.
- `p`: loss event rate (`0 < p <= 1.0`), measured by the receiver.
- `t_RTO`: TCP retransmission timeout estimate (typically `max(4*R, 1.0)` seconds).
- `b`: maximum packets acknowledged by a single TCP ACK (recommended `b = 1` in RFC 5348).

## 3. Receiver-Measured Loss Event Rate (WALI, Section 5)

- Rather than counting individual lost packets, TFRC groups all packet losses or ECN marks occurring within a single RTT into **one loss event**, matching TCP's once-per-RTT congestion response.
- The receiver computes the **Average Loss Interval (`I_mean`)** over the `n = 8` most recent loss intervals using the Weighted Average Loss Interval (WALI) filter with weights `[1.0, 1.0, 1.0, 1.0, 0.8, 0.6, 0.4, 0.2]`, and sets `p = 1 / I_mean`.
- The receiver sends a feedback packet at least **once per RTT** (and immediately upon detecting a new loss event) reporting `p`, the received rate `X_recv`, and elapsed delay `t_delay` for sender RTT estimation.

## 4. Sender Rate Pacing, Slow-Start, and No-Feedback Timer (Section 4)

- **Initial slow-start**: Before the first loss event (`p == 0`), the sender roughly doubles its sending rate each RTT (`min(2*X, 2*X_recv)`), bounded by the initial rate window (RFC 3390).
- **Rate capping**: After loss, the sender sets `X = max(min(X_Bps, 2*X_recv), s / t_mbi)` (where `t_mbi = 64s`) and paces packets smoothly at inter-packet interval `s / X`.
- **No-feedback timer**: If the sender receives no feedback for `max(4*R, 2*s/X)` seconds, it halves its sending rate (`X = max(X/2, s/t_mbi)`) to guarantee congestion collapse protection even if the reverse path fails.

## 5. Operational Limitations

- TFRC assumes roughly uniform packet sizes (for variable-size media frames, RFC 4828 specifies TFRC-SP small-packet mode).
- Because TFRC reacts more slowly to sudden capacity increases and decreases than AIMD, it is suited to smooth media streams rather than short bulk transfers or RPC bursts.

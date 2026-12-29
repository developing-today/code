# RFC 2861: TCP Congestion Window Validation Research Supplement

- **Batch**: `21513-b493` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B655-B657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 2861 -- TCP Congestion Window Validation](https://www.rfc-editor.org/info/rfc2861/) (M. Handley, J. Padhye, S. Floyd, June 2000; Experimental; later obsoleted by RFC 7661)

## 1. Problem Statement

Standard TCP congestion control (RFC 2581) assumes a sender continuously backlogs data to probe available capacity via Additive-Increase, Multiplicative-Decrease (AIMD). When a TCP connection is _application-limited_ (sending at a rate below what `cwnd` allows, such as interactive RPC, persistent HTTP, or bursty streaming) or _idle_ for more than one Retransmission Timeout (RTO):

1. Increasing `cwnd` on arriving ACKs when `cwnd` was never fully utilized lets `cwnd` grow to an unvalidated value.
2. When the application later emits a sudden burst, the stale `cwnd` injects an unpaced wave of packets into queues that may now be congested, causing packet drops and retransmission timeouts.
3. Conversely, RFC 2581's abrupt reset of `cwnd` to the initial window after an idle period penalizes bursty connections unnecessarily while ignoring application-limited periods completely.

## 2. Core CWV Algorithm (RFC 2861 Section 3)

RFC 2861 introduces three state variables -- `T_last` (time of last sent segment), `T_prev` (last time `cwnd` was fully used or reduced), and `W_used` (maximum flight size observed since `T_prev`) -- and governs two regimes:

- **Preventing unvalidated growth**: When an ACK arrives and the congestion window is not fully utilized (application-limited), the sender MUST NOT increase `cwnd`.
- **Application-limited decay (once per RTO)**: If the sender remains application-limited for at least one RTO (`tcpnow - T_prev >= RTO`):
  1. Preserve connection history in `ssthresh`: `ssthresh = max(ssthresh, 3 * cwnd / 4)`.
  2. Decay `cwnd` halfway toward `W_used`: `cwnd = (min(cwnd, rwnd) + W_used) / 2`.
  3. Reset `W_used = 0` and `T_prev = tcpnow` so at most one reduction occurs per RTO.
- **Idle-period decay**: When sending a new segment after an idle period exceeding one RTO (`tcpnow - T_last >= RTO`), update `ssthresh = max(ssthresh, 3 * cwnd / 4)` and halve `cwnd` once for each elapsed RTO (down to the initial window floor), then slow-start back up toward `ssthresh`.

## 3. Role of `ssthresh` & Experimental Findings

- **History preservation**: Updating `ssthresh = max(ssthresh, 3 * cwnd / 4)` before reducing `cwnd` allows a connection resuming after a brief pause to slow-start rapidly back to 75% of its prior validated rate rather than creeping back in linear congestion avoidance.
- **FreeBSD 3.2 & NS simulations**: Handley, Padhye, and Floyd reported that avoiding unvalidated bursts reduced packet loss and retransmission timeouts, improving transfer completion time by roughly 30% in their bursty-traffic FreeBSD 3.2 experiments compared with unmodified TCP.

## 4. Historical Evolution & Obsolescence

RFC 2861 was published as Experimental and deployed widely (including as a configurable Linux TCP option). Operational experience showed that halving `cwnd` every RTO could be overly aggressive for modern rate-limited multimedia and persistent web flows; **RFC 7661** (_Updating TCP to Support Rate-Limited Traffic_) subsequently obsoleted RFC 2861 with NewCWV, introducing a five-minute non-validated phase and pipeACK tracking.

## 5. References

- Handley, M., Padhye, J., & Floyd, S. (2000). _TCP Congestion Window Validation_ (RFC 2861). IETF. https://www.rfc-editor.org/info/rfc2861/
- DOI: https://doi.org/10.17487/RFC2861

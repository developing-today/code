# Research Supplement: IETF RFC 6817 -- Low Extra Delay Background Transport (LEDBAT)

- **Track / Slice**: Track B (B640-B642)
- **Batch**: `21513-b482` (`code-producer-seat`)
- **Base Commit**: `716d6602fc3ade8bf8dd78af058a68f823f85df3`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Shalunov, G. Hazel, J. Iyengar, and M. Kuehlewind, _Low Extra Delay Background Transport (LEDBAT)_, IETF RFC 6817, Experimental, December 2012 ([RFC Editor](https://www.rfc-editor.org/info/rfc6817/)); related ICCRG context ([draft-irtf-iccrg-rledbat-04](https://www.ietf.org/archive/id/draft-irtf-iccrg-rledbat-04.html))

## 1. Purpose and Less-Than-Best-Effort (LBE) Goals

RFC 6817 specifies **LEDBAT**, an experimental delay-based congestion control algorithm intended for background bulk transfers (such as software updates, peer-to-peer replication, or off-peak backups) that should saturate spare bottleneck capacity without degrading interactive foreground traffic.

LEDBAT defines three explicit design goals:

1. **Saturate idle links with low delay**: Utilize available end-to-end bandwidth while keeping bottleneck queuing delay low when no competing flows are active.
2. **Bound induced queuing delay**: Keep the extra queuing delay introduced by the LEDBAT flow at or below a configurable `TARGET` threshold.
3. **Yield quickly to standard TCP**: Rapidly back off whenever a competing standard best-effort TCP flow shares the same bottleneck queue.

## 2. Delay Estimation and Congestion Window Control

Rather than waiting for packet drops to signal congestion, LEDBAT continuously measures one-way delay (OWD) samples and tracks a rolling minimum base delay to isolate queuing delay from propagation delay and clock offset:

- **Queuing delay estimate**:
  - `queuing_delay = current_delay - base_delay`
  - Using one-way delay differences cancels constant clock offset between sender and receiver (clock skew is mitigated over rolling windows of `base_delay` history).
- **Proportional controller**:
  - On acknowledgement, LEDBAT computes `off_target = (TARGET - queuing_delay) / TARGET`.
  - The congestion window (`cwnd`) is adjusted proportionally to `off_target`, scaled by `GAIN` and the fraction of the window acknowledged (`bytes_newly_acked / cwnd`).
  - When `queuing_delay < TARGET`, `cwnd` grows linearly (capped so it does not ramp faster than standard TCP); when `queuing_delay > TARGET`, `cwnd` shrinks linearly.
- **Application-limited clamping**:
  - `cwnd` is clamped by `max_allowed_cwnd` based on actual flight size plus `ALLOWED_INCREASE` so an idle or application-limited sender cannot accumulate an unbounded window and burst into the bottleneck.
- **Packet-loss fallback and TCP safety**:
  - Upon packet loss, LEDBAT halves `cwnd` (at most once per RTT), preserving standard TCP-friendly backoff under severe congestion or AQM drops.
  - `INIT_CWND` and `MIN_CWND` MUST be no larger than those permitted for standard TCP (RFC 5681).

## 3. Protocol Independence and Operational Caveats

| Property                           | RFC 6817 Specification / Implication                                                                                                                                                                                                                               |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Layer / transport neutrality**   | Defined as a congestion-control algorithm independent of wire framing; deployable over UDP transports (e.g., uTP) or TCP/QUIC variants and compatible with IPsec, TLS, and DTLS.                                                                                   |
| **Latecomer advantage**            | A newly arriving LEDBAT flow may observe an already-elevated queue as its `base_delay`, causing it to push the queue higher than `TARGET` until the earlier flow backs off; periodic slowdowns or receiver-driven variants (such as rLEDBAT) mitigate this effect. |
| **Small-buffer / AQM interaction** | If a bottleneck queue is shallower than `TARGET`, LEDBAT falls back to loss-based behavior and competes similarly to standard TCP rather than strictly yielding.                                                                                                   |

## 4. Relevance to Background Sync and Cache Transfer Design

For bulk artifact replication, binary cache prefetching, or background blob sync in `developing-today/code`:

1. **Separate foreground RPCs from background transfers**: Applying a delay-target LBE controller (or pacing ceiling) on bulk background streams prevents bufferbloat from inflating interactive control-plane RTTs.
2. **Guard against stale `base_delay` drift**: Implementations tracking one-way or RTT delay baselines should maintain bounded sliding-window minima and respect `max_allowed_cwnd` clamping after idle periods.
3. **Preserve loss-based safety floor**: Delay-based control must always retain standard multiplicative decrease on packet loss so congestion collapse cannot occur when delay signals are noisy or masked by shallow queues.

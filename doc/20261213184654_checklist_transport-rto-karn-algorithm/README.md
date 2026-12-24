# Transport RTO & Karn's Algorithm Checklist

Checklist for any custom transport retry/timeout loop — TCP-like reliable
transports, QUIC-style datagram reliability layers, RPC retransmission, and
hand-rolled request/retry code — verifying that round-trip-time (RTT)
estimation cannot be poisoned by retransmissions. The rules are those of
RFC 6298 ("Computing TCP's Retransmission Timer"), §2–§5, plus Karn's
algorithm (Karn & Partridge, 1987).

Filed for developing-today/code#25123 (batch 21513-b117, Track B follow-up;
refs #21513, #18437, #20785). Source supplement:
research-supplement-rfc6298-tcp-retransmission-timer-srtt-rttvar-rto-karn-21513-b117-v1.

## 1. The failure this prevents

When a segment is retransmitted, an ACK that arrives afterwards is
ambiguous: it may acknowledge the original transmission or the
retransmission. If that ambiguous ACK is used as an RTT sample, the sample
is too small (measured from the retransmission) or too large (measured from
the original send), and the smoothed RTT (SRTT) is **poisoned** — typically
downward, which shrinks the retransmission timeout (RTO), which causes more
spurious retransmissions, which produce more ambiguous samples. The loop
feeds itself: SRTT poisoning → premature timeouts → retransmission storms →
congestion collapse. Karn's algorithm breaks the loop at the sampling rule.

## 2. Karn's algorithm — the two rules

1. **Never sample RTT from a retransmitted segment.** An RTT measurement
   may only be taken from a segment that was transmitted exactly once,
   unless the implementation has an unambiguous disambiguation mechanism
   (rule 3).
2. **Back off the RTO on every retransmission.** When a segment is
   retransmitted, double the RTO (exponential backoff) and keep the backed-
   off value until an unambiguous sample arrives. Backoff is not optional
   tuning; it is half of the algorithm — it is what keeps a wrong RTO from
   being retried at the same wrong rate.

Disambiguation alternatives that may substitute for rule 1 (only if
implemented completely):

3. **TCP timestamps (RFC 7323):** echo of the timestamp of the original
   transmission identifies which send an ACK belongs to, so samples from
   retransmitted segments become unambiguous.
4. **Unique per-attempt identifiers:** a nonce/sequence that changes on
   every retransmission attempt (e.g. QUIC packet numbers — a retransmitted
   frame travels in a _new_ packet, so ACK timing is never ambiguous).
   A retry counter that is not visible to the ACK path does not count.

## 3. RFC 6298 estimator — exact form

State: `SRTT` (smoothed RTT), `RTTVAR` (RTT variation), clock granularity
`G`, constants α = 1/8, β = 1/4, K = 4.

- **First measurement R:** `SRTT = R`; `RTTVAR = R/2`.
- **Subsequent unambiguous measurement R′:**
  - `RTTVAR = (1−β)·RTTVAR + β·|SRTT − R′|`
  - `SRTT   = (1−α)·SRTT + α·R′`
  - Update RTTVAR _before_ SRTT (the error term uses the old SRTT).
- **Timeout:** `RTO = SRTT + max(G, K·RTTVAR)`.
- **Bounds:** if the computed RTO is < 1 s, round up to **1 s** (RFC 6298
  §2.4; implementations may use a smaller floor only with evidence — a
  smaller minimum RTO is the classic self-inflicted storm knob). An upper
  bound of at least **60 s** must exist.
- **On timeout:** retransmit, `RTO = 2·RTO` (backoff, §2 rule 2), restart
  the timer. Do not take a sample from the retransmitted segment (§2
  rule 1). When an unambiguous ACK finally arrives, recompute the RTO from
  SRTT/RTTVAR — do not keep the backed-off value forever, and do not snap
  back before a valid sample exists.
- **Measure at most one RTT sample per RTT** (or use timestamps for every
  segment); sampling every ACK over-weights ACK timing artefacts.
- **Restart the timer** whenever a window of data is outstanding and an
  ACK advances the left edge (RFC 6298 §5.3) — a timer left running from
  an old send fires spuriously.

## 4. Worked micro-example

Fresh connection, first sample R = 300 ms: SRTT = 300, RTTVAR = 150,
RTO = 300 + max(G, 600) = 900 ms → floored/rounded per implementation to
≥ 1 s under the strict RFC bound. Second unambiguous sample R′ = 250 ms:
RTTVAR = 0.75·150 + 0.25·|300−250| = 125; SRTT = 0.875·300 + 0.125·250 =
293.75; RTO ≈ 293.75 + 500 = 793.75 ms. Now the segment at t=0 times out
and is retransmitted at the RTO: RTO doubles to ≈1.59 s, **no sample is
taken** when its ACK arrives 100 ms later (ambiguous — it may ack the
original), and the estimator waits for the next never-retransmitted
segment. A loop that instead sampled "100 ms" would drag SRTT toward
~270 ms and its RTO below the true RTT — manufacturing the next timeout.

## 5. Audit of this repo (2026-12-13, lane 1122-H)

Method: GitHub code search over `developing-today/code` for the estimator's
vocabulary (SRTT, RTTVAR, retransmission, Karn). One combined search
completed and returned **0 hits**: no file in this repo implements a custom
SRTT/RTTVAR estimator or names Karn's algorithm — there is no in-repo
hand-rolled RTO computation to violate §2/§3 today; the repo's reliable
transports ride on maintained TCP/QUIC stacks whose estimators implement
RFC 6298 + Karn internally. Follow-up per-term searches (SRTT, Karn,
retransmit) timed out under degraded fleet transport (rc=124 ×4, recorded
in lane 1122-H's scratch), so this audit is bounded to the completed
combined search: the finding is "no custom estimator identified", not a
proof that no retry loop anywhere re-implements timeout logic in other
vocabulary (e.g. generic `backoff` helpers). Any future custom transport,
relay, or retry-with-RTT-estimation code landing in this repo must be
checked against §6 before merge, and §6's last item applies to the
application-level retry loops that do exist: backoff with jitter, a retry
budget, and no RTT inference from retried attempts.

## 6. Review checklist

- [ ] RTT samples are taken only from never-retransmitted segments, or a §2 disambiguation mechanism (timestamps / per-attempt packet numbers) is implemented end-to-end.
- [ ] RTO doubles on every retransmission; backed-off value persists until an unambiguous sample arrives.
- [ ] Estimator matches §3 exactly: α=1/8, β=1/4, K=4, RTTVAR updated before SRTT, `RTO = SRTT + max(G, 4·RTTVAR)`.
- [ ] RTO floor ≥ 1 s (or a documented, evidenced exception) and an upper bound ≥ 60 s exist.
- [ ] At most one RTT sample per RTT without timestamps; timer restart rules (§3, §5.3) implemented.
- [ ] Retry loops above the transport (RPC/HTTP clients) use the same discipline: exponential backoff with jitter, no RTT estimation from retried attempts, and a retry budget — a transport that passes this checklist can still be stormed by an application retry loop that ignores it.
- [ ] Loss of a sample source (e.g. timestamps negotiated off) degrades to rule 1, never to sampling ambiguous ACKs.

## References

- RFC 6298, _Computing TCP's Retransmission Timer_ (Paxson et al., 2011).
- Karn & Partridge, _Improving Round-Trip Time Estimates in Reliable
  Transport Protocols_, SIGCOMM 1987.
- RFC 7323, _TCP Extensions for High Performance_ (timestamps option).
- developing-today/code#25123 (tracking issue), #21513, #18437, #20785.

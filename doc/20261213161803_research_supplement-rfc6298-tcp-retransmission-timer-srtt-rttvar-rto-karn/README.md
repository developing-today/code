# Research Supplement: RFC 6298 -- TCP Retransmission Timer (`SRTT`, `RTTVAR`, `RTO`) & Karn's Algorithm

- **Batch**: `21513-b117` (`code-producer-seat`)
- **Track / Cells**: Track B (`B154`-`B156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes TCP Retransmission Timeout (`RTO`) estimation, EWMA smoothing parameters, Karn's Algorithm ambiguity exclusion, and RFC 7323 Timestamp disambiguation from [RFC 6298: Computing TCP's Retransmission Timer](https://www.rfc-editor.org/info/rfc6298/) (which obsoletes RFC 2988) and [RFC 7323: TCP Extensions for High Performance](https://www.rfc-editor.org/rfc/rfc7323).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `SRTT`, `RTTVAR`, Clock Granularity `G` & `RTO` Floor

- **Initial `RTO`**: Until an RTT measurement is made, `RTO` SHOULD be set to **1 second** (reduced from 3 seconds in RFC 2988).
- **First Measurement `R`**:
  - `SRTT <- R`
  - `RTTVAR <- R / 2`
  - `RTO <- SRTT + max(G, K * RTTVAR)` where `K = 4` and clock granularity `G <= 100 msec` is recommended.
- **Subsequent Measurements `R'`**:
  - `RTTVAR <- (1 - beta) * RTTVAR + beta * |SRTT - R'|` (`beta = 1/4`)
  - `SRTT <- (1 - alpha) * SRTT + alpha * R'` (`alpha = 1/8`)
  - `RTO <- SRTT + max(G, K * RTTVAR)`
- **Minimum & Maximum Bounds**: Whenever `RTO` is computed, if it is less than **1 second**, it SHOULD be rounded up to **1 second** (conservative floor against spurious retransmissions on delayed ACKs). A maximum bound MAY be placed on `RTO` provided it is at least 60 seconds.

### 2.2 Karn's Algorithm, TCP Timestamps & Exponential Backoff

- **Sampling Cadence & Karn's Algorithm**: A TCP sender MUST take at least one RTT measurement per RTT unless disallowed by **Karn's Algorithm**, which forbids taking RTT samples from segments that have been retransmitted because the sender cannot tell whether an incoming ACK acknowledges the original transmission or the retransmission.
- **RFC 7323 Timestamp Disambiguation**: When TCP Timestamps (RFC 7323, `TSval`/`TSecr`) are negotiated, each ACK echoes the exact `TSval` of the triggering segment, resolving retransmission ambiguity and enabling safe RTT sampling on every ACK.
- **Timer Management & Backoff**: On an RTO expiration, the sender retransmits the earliest unacknowledged segment and backs off the timer (`RTO <- RTO * 2`, subject to any upper cap). A sender MUST NOT retransmit a segment earlier than one `RTO` after its previous transmission (outside fast/SACK recovery).

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                                      | Guardrail                                                                                               |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Poisoned `SRTT` / `RTTVAR` after packet loss        | Updating RTT estimators from ACKs of retransmitted segments without Timestamps                  | Enforce Karn's Algorithm strictly when RFC 7323 Timestamps are absent                                   |
| Spurious timeouts on low-RTT LANs with delayed ACKs | Setting `RTO` floor well below delayed-ACK timers without high-resolution RTT variance tracking | Respect the RFC 6298 1s floor (or carefully tuned `RTO_min` with RFC 7323 + RACK-TLP) and `G <= 100ms`  |
| Retransmission storm during persistent congestion   | Retransmitting without exponential backoff on consecutive RTO expirations                       | Double `RTO` on each consecutive timeout (`RTO <- RTO * 2`) until an unambiguous ACK advances `SND.UNA` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6298: Computing TCP's Retransmission Timer -- RFC Editor](https://www.rfc-editor.org/info/rfc6298/)
- [RFC 7323: TCP Extensions for High Performance -- RFC Editor](https://www.rfc-editor.org/rfc/rfc7323)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Poisoned `SRTT` / `RTTVAR` after packet loss | Updating RTT estimators from ACKs of retransmitted segments without Timestamps | Enforce Karn's Algorithm strictly when RFC 7323 Timestamps are absent |
  | Spurious timeouts on low-RTT LANs with delayed ACKs | Setting `RTO` floor well below delayed-ACK timers without high-resolution RTT variance tracking | Respect the RFC 6298 1s floor (or carefully tuned `RTO_min` with RFC 7323 + RACK-TLP) and `G <= 100ms` |
  | Retransmission storm during persistent congestion | Retransmitting without exponential backoff on consecutive RTO expirations | Double `RTO` on each consecutive timeout (`RTO <- RTO * 2`) until an unambiguous ACK advances `SND.UNA` |

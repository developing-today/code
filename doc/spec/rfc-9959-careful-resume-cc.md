# RFC 9959: Careful Resume: Convergence of Congestion Control from Retained State

## Document Metadata

- **RFC Number:** 9959
- **Title:** Careful Resume: Convergence of Congestion Control from Retained State
- **Category:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Transport and Services Working Group (TSVWG) / Web and Internet Transport (WIT)
- **Published:** May 2026
- **Authors:** N. Kuhn (Thales Alenia Space), E. Stephan (Orange), G. Fairhurst (University of Aberdeen), R. Secchi (University of Aberdeen), C. Huitema (Private Octopus Inc.)
- **DOI:** `10.17487/RFC9959`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9959/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9959 specifies **Careful Resume**, a standards-track sender-side method enabling Internet transports (such as QUIC and TCP) to ramp up congestion control (CC) faster on high Bandwidth-Delay Product (BDP) paths by cautiously reusing previously observed path parameters (`saved_cwnd` and `saved_rtt`) associated with the same `Remote Endpoint`. It targets transfers significantly larger than the Initial Window (`IW`) over paths where `BDP >> IW`, such as satellite or long-haul broadband links, while bounding harm to competing flows if path conditions changed.

### Saved Parameters & Remote Endpoint (Sections 2.2, 3.1)

- **`Remote Endpoint`:** Implementation-dependent path key combining a local sending interface identifier and destination unicast/anycast IP (optionally DSCP).
- **Retained State:** At most **one** set of CC parameters (`saved_remote_endpoint`, `saved_cwnd`, `saved_rtt`, `Lifetime`) **MUST** be retained per Remote Endpoint (updated on newer observations). Senders may skip saving if measured CWND `< 4 * IW`.
- **Single-Use Concurrency Rule (Section 3.2, 4.2):** Only **one** connection may consume a given `saved_cwnd` at a time to prevent concurrent flows from multiplying bottleneck overshoot.

## 2. State Machine and Phase Rules (Section 3)

Careful Resume progresses through four phases before returning to Normal CC:

| Phase                 | Entry Action                                                                               | CWND & Pacing Behavior                                                                                                                      | Exit / Transition Conditions                                                                                                                                                                                                                                                                                                |
| --------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Reconnaissance** | `CWND = IW`                                                                                | Normal CC (Slow Start on ACKs); measure `current RTT`                                                                                       | Abort to Normal CC on: congestion (loss/ECN-CE), `saved_cwnd` already in use, path change, `Lifetime` expired, or `min_RTT <= saved_rtt / 2` (or `> 10 * saved_rtt`, Sec 4.2.1). Enter **Unvalidated** once initial data (IW) is ACKed without congestion.                                                                  |
| **2. Unvalidated**    | `PipeSize = flight_size`; `jump_cwnd <= Min(max_jump, saved_cwnd / 2)`; `CWND = jump_cwnd` | Do **not** grow CWND; **MUST pace** all packets using `current RTT` (`ITT = current_RTT * MPS / jump_cwnd`); `PipeSize += newly_acked`      | Enter **Safe Retreat** immediately on congestion (loss/ECN-CE) or path change. Exit to **Validating** (or Normal CC if rate-limited: `flight_size < IW` or `flight_size <= PipeSize`) when `flight_size == CWND`, first unvalidated packet is ACKed, or `> 1 RTT` elapses; set `CWND = flight_size` on entry to Validating. |
| **3. Validating**     | `CWND = flight_size` (if `flight_size > PipeSize`)                                         | Normal CC CWND growth on ACKs; `PipeSize += newly_acked`                                                                                    | Enter **Safe Retreat** on any loss or ECN-CE. Exit to Normal CC when the **last** unvalidated packet (or higher) is ACKed without congestion.                                                                                                                                                                               |
| **4. Safe Retreat**   | Delete saved CC params; **MUST** reduce `CWND <= PipeSize / 2` (QUIC min 2 pkts)           | **MUST NOT** increase CWND; continue `PipeSize += newly_acked`; drain unvalidated packets & run loss recovery (do **not** use PRR, Sec 4.5) | Exit to Normal CC when the last unvalidated packet (or later) is ACKed, setting `ssthresh <= PipeSize * Beta` (`Beta in [0.5, 1]`, default `0.5`; CUBIC `0.7`).                                                                                                                                                             |

### Persistent Congestion (Section 3.6)

On persistent congestion (e.g., RTO expiry), the sender immediately stops Careful Resume and reverts to Normal CC.

## 3. Safety Invariants and Implementation Guidelines (Section 4)

- **Half-Capacity Cap (`saved_cwnd / 2`):** Restricting `jump_cwnd <= Min(max_jump, saved_cwnd / 2)` protects competing flows that joined the bottleneck since the saved measurement.
- **RTT Sanity Window (`0.5x` to `10x`):** Rejecting `min_RTT <= saved_rtt / 2` prevents the resumed sending rate from exceeding the previously observed rate; `current_RTT > 10 * saved_rtt` signals a path change.
- **No PRR During Safe Retreat (Section 4.5):** Proportional Rate Reduction (RFC 9937) assumes gradual reduction from Congestion Avoidance and is unsafe after an unvalidated CWND jump overshoot; Safe Retreat cuts CWND immediately to `<= PipeSize / 2`.
- **Transport Flow-Control Coordination (Section 4.7):** Receivers may need larger TCP `rwnd` or proactive QUIC `MAX_DATA` frames so flow control does not mask the resumed CWND.
- **BBR Adaptation (Appendix C):** Uses a `carefully-resuming` flag during BBR Startup (probing rate = `saved_bw / 2` for 2 rounds). If congestion forces entry into Drain while `carefully-resuming == True`, delivery rates measured during Drain **MUST** be discarded as tainted.

## 4. Operational, Security, and IANA Considerations (Sections 5, 6, 7)

- **Operational Controls (Section 5):** Operators bound risk via `max_jump`, `Remote Endpoint` scoping, and `Lifetime` (short lifetimes in minutes for dynamic/shared bottlenecks; longer only for stable dedicated paths). Anycast deployments serving geographically disparate paths should not share or reuse saved CC parameters across locations.
- **Security (Section 7):** Inherits standard sender-based CC trust assumptions on receiver ACKs and transport-layer authentication.
- **No IANA Actions (Section 6).**

## 5. Implementation Checklist

- [ ] Store at most one `(saved_cwnd, saved_rtt, Lifetime)` tuple per `Remote Endpoint` and enforce single-connection consumption.
- [ ] Gate Unvalidated Phase entry on Reconnaissance ACK of IW with zero congestion and `saved_rtt / 2 < min_RTT <= 10 * saved_rtt`.
- [ ] Enforce `jump_cwnd <= Min(max_jump, saved_cwnd / 2)` and mandatory pacing based on `current RTT`.
- [ ] On loss/ECN-CE in Unvalidated or Validating, delete saved params, cut `CWND <= PipeSize / 2` without PRR, hold CWND flat through Safe Retreat, and set `ssthresh <= PipeSize * Beta` on exit.
- [ ] For BBR senders, discard delivery-rate samples taken in Drain while `carefully-resuming` is True.

## 6. References

- RFC 2914 (Congestion Control Principles), RFC 5681 (TCP CC), RFC 6928 (Initial Window)
- RFC 7661 (Updating TCP for Rate-Limited Traffic), RFC 8085 (UDP Usage Guidelines)
- RFC 9000 / RFC 9002 (QUIC Transport & Loss Detection/CC), RFC 9040 (TCB Interdependence)
- RFC 9406 (HyStart++), RFC 9438 (CUBIC), RFC 9937 (Proportional Rate Reduction)

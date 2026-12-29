# RFC 9957: The DOCSIS Queue Protection Algorithm to Preserve Low Latency

## Document Metadata

- **RFC Number:** 9957
- **Title:** The DOCSIS Queue Protection Algorithm to Preserve Low Latency
- **Category:** Informational (Independent Submission Stream)
- **Published:** May 2026
- **Authors:** B. Briscoe, Ed. (Independent), G. White (CableLabs)
- **DOI:** `10.17487/RFC9957`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9957/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Placement

RFC 9957 documents the **Queue Protection (QProt)** algorithm introduced in DOCSIS 3.1 (Annex P) for Dual-Queue Low-Latency DOCSIS links (analogous to IETF DualQ Coupled AQM, RFC 9332). A shared Low-Latency (LL) queue achieves sub-millisecond queuing delay only when all flows using it behave in a non-queue-building way (either L4S scalable congestion control per RFC 9331 or smooth NQB traffic per RFC 9956). QProt detects flows that build queues -- accidentally or maliciously -- and sanctions offending packets by redirecting them to the Classic queue.

- **Data-Path Placement:** Runs at the ingress to the LL queue (on the Cable Modem for upstream; on the CMTS for downstream), **after** classification and Native LL AQM ECN-marking, and **before** enqueuing into the LL queue.
- **Zero Normal Intervention:** When no misbehaving flow builds a queue, QProt does not alter packet classification or forwarding.

## 2. Architecture: Mechanism vs. Policy (Section 2)

QProt cleanly separates **mechanism** (suitable for hardware acceleration) from **policy** (best kept in firmware/software for future tuning):

1. **Mechanism (`pick_bucket`, `fill_bucket`, `calcProbNative`):**
   - Identifies microflows (typically innermost IP 5-tuple, or 4-tuple with IPsec ESP SPI).
   - Tracks a per-flow **queuing score** proportional to the flow's **congestion-rate** (arriving bytes scaled by the Native LL AQM marking probability `probNative in [0, 1]`), aged at a constant rate `AGING`.
   - Transforms the score into **time units** by dividing by `AGING`, storing only a bucket expiry timestamp `t_exp` (`qLscore = t_exp - now`), so aging happens implicitly as wall-clock time advances.
   - Well-behaved flows release their bucket state between packets; only persistent queue-building flows hold buckets.
2. **Policy (`qprotect`):**
   - Evaluates each arriving packet once against shared queue delay (`qdelay`) and the flow's queuing score (`qLscore`).
   - Sanctions offending packets by returning `EXIT_SANCTION` and redirecting them to the Classic queue (`CQ`), inducing mild delay/reordering as an incentive against mis-marking without altering the end-to-end ECN field (preserving RFC 9331 Section 5.4.1.2).

## 3. Core Parameters and Defaults (Section 4.1)

| Parameter / Constant   | Default                    | Meaning                                                     |
| ---------------------- | -------------------------- | ----------------------------------------------------------- |
| `QPROTECT_ON`          | `TRUE`                     | Enables Queue Protection                                    |
| `MAXTH_us`             | `1000 us`                  | Max Native LL AQM marking ramp threshold                    |
| `LG_RANGE`             | `19` (`524,288 ns`)        | Log2 of AQM linear ramp width (`~525 us`)                   |
| `CRITICALqL_us`        | `MAXTH_us` (`1000 us`)     | LL queue delay threshold (`actual harm` gate)               |
| `CRITICALqLSCORE_us`   | `4000 us`                  | Threshold queuing score (burst tolerance knob)              |
| `LG_AGING`             | `19` (`2^19 B/s ~ 4 Mb/s`) | Constant aging rate (log2 bytes/sec)                        |
| `qLSCORE_MAX`          | `5 s` (`5E9 / T_RES`)      | Hard cap on queuing score (unconditional sanction)          |
| `BI_SIZE` / `NBUCKETS` | `5` / `32` (+1 dregs)      | Non-default buckets (`2^5 = 32`) plus 1 shared dregs bucket |
| `ATTEMPTS`             | `2`                        | Hash slices checked per packet before falling back to dregs |

## 4. Data-Path Algorithm Walk-Through (Section 4.2)

1. **`calcProbNative(qdelay)`:** Linear ramp from `0` at `MINTH = max(MAXTH - RANGE, FLOOR)` to `MAX_PROB = 1` at `MAXTH = MINTH + RANGE`, where `FLOOR = 2 * 8 * 2000 * 10^9 / MAX_RATE` (minimum 2-MTU floor on slow links).
2. **`pick_bucket(uflow)`:** Computes one 32-bit hash `h32 = hash32(uflow)` and inspects `ATTEMPTS` (default 2) `BI_SIZE`-bit slices.
   - Always finishes all `ATTEMPTS` ownership checks before recycling an expired bucket (`t_exp <= now`), preventing duplicate live entries for the same flow.
   - If all candidate buckets are live and owned by other flows, falls back to the shared **dregs** bucket (`buckets[NBUCKETS]`).
3. **`fill_bucket(bckt_id, pkt_sz, probNative)`:**
   ```text
   qLscore = min(buckets[bckt_id].t_exp - now + probNative * pkt_sz / AGING, qLSCORE_MAX)
   buckets[bckt_id].t_exp = now + qLscore
   ```
4. **`qprotect(packet)` Sanction Condition:**
   ```text
   if ( (qdelay > CRITICALqL && qdelay * qLscore > CRITICALqL * CRITICALqLSCORE)
        || (qLscore >= qLSCORE_MAX) ) -> EXIT_SANCTION (redirect to Classic queue)
   else -> EXIT_SUCCESS (forward to LL queue)
   ```
   Scaling the score threshold inversely with `qdelay / CRITICALqL` raises the bar as queue delay grows, avoiding costly per-packet queue scans while protecting VPN aggregates when `qdelay <= CRITICALqL`.

## 5. Sender Compliance Objective (Section 3)

Because QProt uses the same `probNative` variable that drives ECN-CE marking in the LL queue, the scoring basis is externally visible to responsive ECN-capable senders:

- A flow avoids triggering QProt by keeping its **congestion-rate** (bit rate of CE-marked packets) below `AGING` (`~4 Mb/s` default; recommended steady-state margin `~1 Mb/s`).
- Scalable controllers (DCTCP, TCP Prague, BBRv3, L4S SCReAM) naturally maintain a constant congestion-volume per RTT independent of link capacity or competing flow count, making a single constant `AGING` valid across link speeds.

## 6. Security & Resource Exhaustion Analysis (Section 8)

- **Flow-State Exhaustion (Section 8.1.1):** With `NBUCKETS = 32` and `ATTEMPTS = 2`, pushing arriving innocent flows into the shared dregs bucket with 99% probability requires ~94 simultaneous attack flows each sustaining > `4 Mb/s` (`> 400 Mb/s` total). Attack cost scales linearly with `NBUCKETS`.
- **Graceful Degradation:** Incorrect sanctioning redirects packets to the Classic queue (causing reordering/delay) rather than dropping them; whole-flow discard is explicitly **not recommended** because attackers could weaponize it into packet deletion against innocent flows.
- **No IANA Actions (Section 7).**

## 7. Implementation Checklist

- [ ] Compute `probNative` on every LL packet arrival (including non-ECN packets) so QProt scores NQB and L4S traffic uniformly.
- [ ] Complete all `ATTEMPTS` bucket ownership checks before recycling an expired bucket; fall back to `buckets[NBUCKETS]` (dregs).
- [ ] Use integer fixed-point arithmetic with overflow guards and resolution `T_RES <= 1/10` of expected packet interarrival time.
- [ ] Preserve end-to-end IP ECN bits when redirecting sanctioned packets to the Classic queue.

## 8. References

- RFC 3168 / RFC 8311 / RFC 9331: IP ECN and L4S ECN Protocol
- RFC 9330 / RFC 9332: L4S Architecture and DualQ Coupled AQM
- RFC 9956: A Non-Queue-Building Per-Hop Behavior (NQB PHB) for Differentiated Services
- CableLabs CM-SP-MULPIv3.1 (DOCSIS 3.1 Annex P)

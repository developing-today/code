# Track B Research Supplement (B901-B903): Fast Recovery for EVPN Designated Forwarder Election (RFC 9722)

- **Batch**: `21513-b681` (`primary-producer-seat`)
- **Track / Items**: Track B (`B901`, `B902`, `B903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9722 - Fast Recovery for EVPN Designated Forwarder Election](https://www.rfc-editor.org/info/rfc9722/) (May 2025, Proposed Standard, updates RFC 8584, BESS WG / RTG Area, Authors: P. Brissette, A. Sajassi, LA. Burdet (Ed.), J. Drake, J. Rabadan, DOI: https://doi.org/10.17487/RFC9722)

## 1. B901: Problem Space and Time-Synchronized Service Carving Architecture

Baseline EVPN multihoming Designated Forwarder (DF) election (RFC 7432 and RFC 8584) depends on a static 3-second peering timer to wait for Ethernet Segment Route Type 4 (RT-4) propagation across peering Provider Edges (PEs). This static timer introduces a hard trade-off:

- Extending the timer increases blackhole packet drop duration during PE or link recovery.
- Shortening the timer risks transient forwarding loops and duplicate BUM (Broadcast, Unknown Unicast, Multicast) frames when peers carve services at different instants.

RFC 9722 eliminates dependence on peering-timer guesswork by assuming a common clock reference across peering PEs (via NTP or PTP) and using unidirectional BGP signaling on RT-4 to advertise an absolute **Service Carving Time (SCT)**. Because SCT is an absolute timestamp independent of EVI count and BGP propagation jitter, the 3-second loss window compresses to milliseconds (with a default **skew** parameter of **10 ms**).

### Coordinated Transition Timeline

1. The recovering PE advertises its RT-4 carrying an absolute SCT value in the future.
2. Existing peering PEs receiving the RT-4 perform DF-to-Non-DF (NDF) transitions at **`SCT - skew`**, proactively halting forwarding before the new DF activates.
3. Existing peering PEs perform NDF-to-DF transitions at **`SCT`**, and the recovering PE itself carves and enters DF at **`SCT`**.
4. Splitting DF-to-NDF (`SCT - skew`) from NDF-to-DF (`SCT`) enforces a make-after-break guard band of `skew` milliseconds that prevents transient duplicate frames and loops without multi-second blackholing.

## 2. B902: BGP Wire Encoding, Capabilities, and IANA Assignments

RFC 9722 defines two IANA-registered protocol extensions for EVPN BGP signaling:

| Protocol Element                                  | Registry / Codepoint                                                                                                            | Wire Format & Semantics                                                                                                                                                                                                  |
| :------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Service Carving Time (SCT) Extended Community** | EVPN Extended Community: **Type `0x06`, Sub-Type `0x0F`**                                                                       | Carries a 32-bit NTP Timestamp Seconds field plus the high-order 16-bit NTP Timestamp Fraction field (15-microsecond / `2^-16` s resolution; lower 16 fractional bits zeroed upon reconstruction; NTP epoch 1900-01-01). |
| **Time Synchronization (`T`) Capability Bit**     | DF Election Capabilities Bitmap: **Bit `3`** (Bit 27 of DF Election Extended Community, Type `0x06`, Sub-Type `0x06`, RFC 8584) | Advertises PE support for SCT-based synchronized carving.                                                                                                                                                                |

### Backwards Compatibility Rule

All PEs attached to an Ethernet Segment MUST advertise `T=1` for synchronized carving to operate. If any peering PE on the Ethernet Segment lacks `T=1`, all participating PEs immediately revert to legacy RFC 7432 peering-timer behavior to avoid unsynchronized carving skew.

## 3. B903: FSM Updates, Timestamp Validation, and Concurrency Guarantees

### RFC 8584 FSM Modification (Section 2.1 Action 9 -> Actions 9.1-9.4)

RFC 9722 updates RFC 8584 Section 2.1 Action 9 into sub-actions `9.1` through `9.4`:

- Rather than immediately transitioning `DF_CALC -> DF_DONE` upon peering timer expiration, PEs defer completion until the advertised SCT milestones.
- At `SCT - skew`, affected PEs execute DF-to-NDF transitions (entering NDF state).
- At `SCT`, affected PEs complete NDF-to-DF transitions and enter `DF_DONE`.

### Security Bounds, Era Rollover, and Concurrent Recovery

- **Timestamp Sanity Bounds**: Receiving PEs MUST validate each incoming SCT against both the past (already elapsed) and an upper bound (recommended to be the local peering timer value). This mitigates both NTP Era 0 rollover edge cases (February 7, 2036) and malicious or misconfigured far-future SCT values that could stall DF election indefinitely. Out-of-range SCTs are discarded, and the PE carves immediately.
- **Concurrent Recoveries**: When multiple PEs recover concurrently and advertise distinct SCTs for the same Ethernet Segment, all PEs align on a single unified DF election scheduled at the **largest (latest) received SCT**, preventing intermediate churn.

## 4. Verification and Architectural Takeaways

- Synchronized absolute timestamps decouple failover convergence from EVI scale and BGP route-reflector propagation variance.
- Explicit capability negotiation (`T=1`) and bounded timestamp validation ensure fail-safe fallback to RFC 7432 timers in mixed-vendor or partially upgraded deployments.

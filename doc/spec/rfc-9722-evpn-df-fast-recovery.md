# RFC 9722: Fast Recovery for EVPN Designated Forwarder Election

## Metadata

- **RFC:** 9722
- **Title:** Fast Recovery for EVPN Designated Forwarder Election
- **Published:** May 2025
- **Authors:** P. Brissette, A. Sajassi, L. A. Burdet (Ed.), J. Drake, J. Rabadan
- **Status:** Proposed Standard (Internet Standards Track)
- **Updates:** RFC 8584 (Framework for Ethernet VPN Designated Forwarder Election Extensibility)
- **Stream / Working Group:** IETF / BGP Enabled ServiceS (BESS) / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC9722`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9722/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Problem Statement

In baseline EVPN multihoming (RFC 7432 Section 8.5, extended with HRW in RFC 8584), when a failed PE or ES link recovers, the recovering PE advertises an Ethernet Segment Route Type 4 (RT-4) and waits for a peering discovery timer (default `3 s`) before carving VLANs, whereas already-active peering PEs carve immediately upon receiving RT-4. This causes up to 3 seconds of packet drops per recovery event; shortening the timer risks overlapping DFs, duplicate frames, and L2 loops.

RFC 9722 eliminates the 3-second drop window via clock-synchronized one-way BGP signaling of an absolute **Service Carving Time (SCT)**, reducing the outage window to milliseconds (default skew `10 ms`) independent of the number of EVIs or BGP propagation delay.

## 2. BGP Encoding and IANA Assignments (Sections 2.1 and 6)

### 2.1 Service Carving Time (SCT) Extended Community

Registered in "EVPN Extended Community Sub-Types" (RFC 7153): Type `0x06`, Sub-Type `0x0F`:

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  Type = 0x06  | Sub-Type(0x0F)|       Timestamp Seconds       ~
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
~       Timestamp Seconds       |      Timestamp Fraction       |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- Uses the NTP prime epoch (`0h 1 January 1900 UTC`, RFC 5905).
- **Timestamp Seconds (32 bits):** Unsigned 32-bit NTP seconds.
- **Timestamp Fraction (16 bits):** High-order 16 bits of the 32-bit NTP fraction field (`2^-16 s` ~= `15 microseconds` precision). When reconstructing a 64-bit NTP timestamp, the lower-order 16 bits are zero-filled.

### 2.2 DF Election Extended Community Capability Bit

Registered in "DF Election Capabilities" (RFC 8584, Type `0x06`, Sub-Type `0x06`):

- **Bit 3 (Bit 27 of the Extended Community):** `T` = **Time Synchronization** capability.
- When `T = 1`, the PE signals support for SCT-based synchronized carving alongside the negotiated DF Election Algorithm (e.g., Modulo or HRW).
- A PE not supporting RFC 9722 or receiving an RT-4 without `T = 1` MUST NOT delay DF election.

| Registry                          | Value   | Name                 | Reference |
| --------------------------------- | ------- | -------------------- | --------- |
| EVPN Extended Community Sub-Types | `0x0F`  | Service Carving Time | RFC 9722  |
| DF Election Capabilities          | Bit `3` | Time Synchronization | RFC 9722  |

## 3. Synchronization Procedures and Skew (Sections 2 and 3)

1. **Clock Alignment:** All peering PEs on the ES are synchronized via NTP or PTP. Recovery SHOULD NOT start until clock synchronization has converged.
2. **Recovering PE:** Computes `SCT = local_time + peering_timer` (default 3 s), starts its peering timer, and advertises RT-4 carrying `T = 1` and the SCT Extended Community. At `t = SCT`, it executes both DF-to-NDF and NDF-to-DF transitions.
3. **Existing Active PE(s):** Upon receiving RT-4 with SCT:
   - Executes **DF-to-NDF** transitions at `t = SCT - skew` (default `skew = 10 ms`, configurable for scale/hardware/clock accuracy) so both PEs are briefly NDF, preventing duplicates and loops.
   - Executes **NDF-to-DF** transitions at `t = SCT`.
4. **Concurrent Recoveries (Section 3.1):** If multiple PEs recover concurrently and advertise distinct SCTs, all PEs SHALL perform a single coordinated DF Election at the **largest (latest)** received SCT timestamp.

## 4. Timestamp Verification (Section 2.2)

Because NTP Era is not carried on the wire (next Era rollover: February 7, 2036) and to defend against spoofed timestamps:

- **Past SCT:** If a received SCT is smaller than local current time, the PE MUST discard the SCT and SHALL treat the peer's DF election as already completed (falling back to immediate RFC 7432 carving).
- **Excessively Future SCT:** Implementations MUST validate received SCT against an upper bound (recommended: local peering timer offset). If the offset exceeds the local peering timer, the PE MUST discard the SCT and SHALL treat the peer's DF election as already completed.

## 5. Normative Update to RFC 8584 DF Election FSM (Section 2.3)

Updates Action 9 (`DF_CALC` on `CALCULATED`) in Section 2.1 of RFC 8584 without changing states or events:

- **9.1:** If no SCT was present during `RCVD_ES` (Action 11), proceed directly to `9.4`.
- **9.2:** If an SCT was present, wait until `SCT - skew`, then proceed to `9.3`.
- **9.3:** Assume `NDF` for the VLAN or VLAN bundle and wait the remaining `skew` duration, then proceed to `9.4`.
- **9.4:** Assume the elected role (`DF` or `NDF`) for the VLAN or VLAN bundle and transition to `DF_DONE`.

## 6. Backwards Compatibility and Security (Sections 4--5)

- **Unanimous `T = 1` Requirement:** If any PE attached to the ES does not signal `T = 1` (including a newly arriving RT-4 mid-election), all PEs SHALL cancel SCT delays and immediately revert to baseline RFC 7432 timer behavior.
- **Security:** Inherits RFC 7432 and RFC 8365 control-plane and tunnel security considerations; zero, past, or far-future SCT attacks are bounded by Section 2.2 timestamp verification.

## 7. References

- **Normative:** RFC 2119, RFC 5905, RFC 7153, RFC 7432, RFC 8174, RFC 8365, RFC 8584.
- **Informative:** Thaler & Ravishankar (HRW98).

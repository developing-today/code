# Research Supplement: `RFC 7323` -- TCP Window Scale, Timestamps & PAWS

- **Batch**: `21513-b111` (`code-producer-seat`)
- **Track / Cells**: Track B (`B145`-`B147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes high-bandwidth-delay TCP extensions -- Window Scale (`WSopt`), Timestamps (`TSopt`), Round-Trip Time Measurement (RTTM), and Protection Against Wrapped Sequences (PAWS) -- from [RFC 7323: TCP Extensions for High Performance](https://www.rfc-editor.org/rfc/rfc7323) (September 2014, Borman et al., obsoleting [RFC 1323](https://www.rfc-editor.org/info/rfc1323/)).

## 2. Primary Specification & Grounded Mechanics

### 2.1 TCP Window Scale Option (`WSopt`)

- **Wire Format**: `Kind=3`, `Length=3`, followed by a 1-byte `shift.cnt` scale factor negotiated only in `<SYN>` and `<SYN,ACK>` segments (sent on `<SYN,ACK>` only when received in the peer's `<SYN>`).
- **Purpose**: Scales the 16-bit TCP header receive window field so high bandwidth-delay product links can keep full flight windows open beyond 65,535 bytes.

### 2.2 TCP Timestamps Option (`TSopt`) & RTTM

- **Fields**: Carries a 32-bit monotonically non-decreasing `TSval` (Timestamp Value) and a 32-bit `TSecr` (Timestamp Echo Reply) on both data and `<ACK>` segments once negotiated during the handshake.
- **Shared State (`TS.Recent`)**: A single connection-scoped `TS.Recent` value in the TCP Control Block (TCB) serves both RTTM and PAWS, avoiding separate echo/reply option formats.

### 2.3 Protection Against Wrapped Sequences (PAWS)

- **Single-Connection Duplicate Rejection**: At high transfer speeds, the 32-bit TCP sequence space can wrap within the network's Maximum Segment Lifetime (MSL). PAWS checks incoming segments' `SEG.TSval` against `TS.Recent` and discards any segment whose timestamp is older than recently received timestamps on that connection.
- **Connection-Scoped Boundary (Why `TIME-WAIT` Still Matters)**: PAWS operates strictly within a single connection because `TS.Recent` is kept in the TCB and discarded when the connection closes; PAWS does not replace `TIME-WAIT`'s cross-incarnation duplicate protection without an additional per-host timestamp cache.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                                     | Guardrail                                                                                                           |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Throughput capped at ~64 KiB / RTT on high-latency links | Middlebox strips `WSopt` (`Kind=3`) from `<SYN>` or endpoint disables window scaling           | Verify `WSopt` negotiation in packet captures on both `<SYN>` and `<SYN,ACK>`                                       |
| Spurious packet drops behind NATs sharing IP addresses   | Per-host timestamp caching or non-monotonic `TSval` clocks across hosts behind a single NAT IP | Keep PAWS strictly connection-scoped (`TS.Recent` in TCB) and avoid aggressive cross-connection timestamp recycling |
| Corrupted streams on 10GbE+ long-lived flows             | Disabling `TSopt` removes PAWS protection when 32-bit sequence numbers wrap within MSL         | Keep TCP timestamps (`TSopt` / PAWS) enabled on high-throughput links                                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7323: TCP Extensions for High Performance -- RFC Editor](https://www.rfc-editor.org/rfc/rfc7323)
- [RFC 1323: TCP Extensions for High Performance (historical predecessor) -- RFC Editor](https://www.rfc-editor.org/info/rfc1323/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Throughput capped at ~64 KiB / RTT on high-latency links | Middlebox strips `WSopt` (`Kind=3`) from `<SYN>` or endpoint disables window scaling | Verify `WSopt` negotiation in packet captures on both `<SYN>` and `<SYN,ACK>` |
  | Spurious packet drops behind NATs sharing IP addresses | Per-host timestamp caching or non-monotonic `TSval` clocks across hosts behind a single NAT IP | Keep PAWS strictly connection-scoped (`TS.Recent` in TCB) and avoid aggressive cross-connection timestamp recycling |
  | Corrupted streams on 10GbE+ long-lived flows | Disabling `TSopt` removes PAWS protection when 32-bit sequence numbers wrap within MSL | Keep TCP timestamps (`TSopt` / PAWS) enabled on high-throughput links |

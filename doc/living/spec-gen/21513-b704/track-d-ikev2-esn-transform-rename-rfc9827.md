# Track D (D931-D933): Renaming IKEv2 Transform Type 5 to Sequence Numbers (RFC 9827)

- **Batch**: `21513-b704` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9827](https://www.rfc-editor.org/info/rfc9827/) -- _Renaming the Extended Sequence Numbers (ESN) Transform Type in the Internet Key Exchange Protocol Version 2 (IKEv2)_ (Proposed Standard, November 2025, IETF IPSECME WG; V. Smyslov; DOI `10.17487/RFC9827`; updates RFC 7296)

## 1. Generalized Semantics of Transform Type 5 (D931)

RFC 9827 updates IKEv2 (RFC 7296) so Transform Type 5 defines the general **set of properties of sequence numbers of IPsec packets of a given SA when those packets enter the network**, rather than only toggling 32-bit vs. 64-bit Extended Sequence Numbers:

- **Logical Entity**: Sequence numbers need not be solely the on-wire Sequence Number field; they may be logical counters constructed using implicit state (such as high-order 32-bit counters).
- **SA-Wide Packet Properties**: Properties describe the packet stream of the SA as a whole (not just single-sender behavior); for example, multicast SAs with multiple unsynchronized senders (such as G-IKEv2, RFC 9838) cannot guarantee global sequence-number uniqueness even if each sender increments locally.
- **At Network Ingress**: Properties are defined when packets enter the network, because network duplication or reordering may break uniqueness or monotonicity before reception.
- **Absence Included**: The generalized semantics explicitly cover future IPsec modes where sequence numbers are omitted altogether (for example, Enhanced ESP / EESP) or transmitted as full 64-bit values.

## 2. IANA Registry Renames and Numbering Split (D932)

| Registry / Entry           | Previous Name                                              | Updated Name (RFC 9827)                           | Range / Value |
| -------------------------- | ---------------------------------------------------------- | ------------------------------------------------- | ------------- |
| Transform Type Values      | Extended Sequence Numbers (ESN)                            | Sequence Numbers (SN)                             | Type `5`      |
| Transform Type 5 Registry  | Transform Type 5 - Extended Sequence Numbers Transform IDs | Transform Type 5 - Sequence Numbers Transform IDs | --            |
| Transform ID `0`           | No Extended Sequence Numbers                               | 32-bit Sequential Numbers                         | `0`           |
| Transform ID `1`           | Extended Sequence Numbers                                  | Partially Transmitted 64-bit Sequential Numbers   | `1`           |
| Transform IDs `2-1023`     | Reserved (`2-65535`)                                       | Unassigned                                        | `2-1023`      |
| Transform IDs `1024-65535` | Reserved (`2-65535`)                                       | Reserved for Private Use                          | `1024-65535`  |

## 3. Existing Transform ID Properties and Compatibility (D933)

- **Zero Wire Change**: Bits on the wire and AH (RFC 4302) / ESP (RFC 4303) packet processing for Transform IDs `0` and `1` are completely unchanged; security properties of AH, ESP, and IKEv2 are unaffected.
- **Transform ID `0` (`32-bit Sequential Numbers`)**: Monotonically increasing, non-wrapping, unique 32-bit on-wire counter. Suitable for anti-replay, Implicit IV in ESP (RFC 8750), and IP-TFS Aggregation/Fragmentation (RFC 9347).
- **Transform ID `1` (`Partially Transmitted 64-bit Sequential Numbers`)**: Monotonically increasing, non-wrapping, unique 64-bit counter with low-order 32 bits transmitted on the wire and high-order 32 bits inferred by the receiver. Incoming packets **MUST** be authenticated even when anti-replay is disabled, to maintain high-order counter synchronization.
- **Future Transform ID Guidance**: Specifications defining new Transform IDs under Type `5` should document whether the resulting sequence-number properties support replay protection, Implicit IV uniqueness (RFC 8750), and monotonic-counter protocols (RFC 9347).

## 4. Verification Checklist

- [ ] Verify IKEv2 registry tables and debug/telemetry displays use `Sequence Numbers (SN)` for Transform Type `5` and updated names for Transform IDs `0` and `1`.
- [ ] Verify parser/allocator treats `2-1023` as Unassigned and `1024-65535` as Reserved for Private Use.
- [ ] Verify AH/ESP wire encoding and anti-replay / Implicit IV / IP-TFS compatibility remain bit-identical for IDs `0` and `1`.

## 5. Related Governance

- Fleet scheduler governance and Surface 5 Mac launchd / Surface 4 workflow inventory are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md).

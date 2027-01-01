# RFC 9947: Application of the Alternate-Marking Method to the Segment Routing Header

- **RFC:** 9947
- **Title:** Application of the Alternate-Marking Method to the Segment Routing Header
- **Status:** Experimental (Independent Submission Stream; no IETF consensus)
- **Stream:** Independent Submission
- **Published:** March 2026
- **Authors:** G. Fioccola (Huawei), T. Zhou (Huawei), G. Mishra (Verizon), X. Wang (Ruijie), G. Zhang (China Mobile), M. Cociglio
- **DOI:** `10.17487/RFC9947`
- **Source:** https://www.rfc-editor.org/info/rfc9947/

## 1. Purpose and Relationship to RFC 9343

RFC 9947 defines an experimental alternative to the Standards Track IPv6 Alternate-Marking encapsulation in RFC 9343 (which uses IPv6 Hop-by-Hop or Destination Options extension headers). Instead of adding a separate extension header, RFC 9947 encodes Alternate-Marking (RFC 9341 / RFC 9342) telemetry directly inside an **SRH AltMark TLV** carried in the IPv6 Segment Routing Header (SRH, RFC 8754). The experiment targets SRv6-only controlled domains (RFC 8402, RFC 8799) to evaluate whether embedding AltMark metadata inside the SRH leverages fast-path SRH hardware parsing on SR nodes where IPv6 Destination Options may otherwise traverse slow paths.

## 2. SRH AltMark TLV Format

### 2.1 Base TLV Fields (Sections 3 and 3.1)

| Field          | Width   | Semantics                                                                                                                                                        |
| -------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SRH TLV Type` | 8 bits  | Experimental code point chosen from range `124-126` (coordinated per SR domain; does not change en route).                                                       |
| `SRH TLV Len`  | 8 bits  | `6` bytes when Enhanced Alternate Marking is not in use.                                                                                                         |
| `FlowMonID`    | 20 bits | Flow monitoring identifier for packet loss and delay correlation.                                                                                                |
| `L`            | 1 bit   | Loss marking bit.                                                                                                                                                |
| `D`            | 1 bit   | Delay marking bit.                                                                                                                                               |
| `NH`           | 4 bits  | Next Header / extension selector: `0x0` = no extended fields; `0x9` = Enhanced Alternate Marking extended data fields present; `0x1-0x8` and `0xA-0xF` reserved. |

### 2.2 Optional Extended Data Fields (`NH = 0x9`, Section 3.2)

When `NH = 0x9`, the TLV carries Enhanced Alternate Marking metadata:

- **`FlowMonID Ext` (20 bits):** Extends the flow monitoring identifier to reduce hash/ID collisions in large domains.
- **Flags (4 bits):**
  - `M`: Measurement mode (`0` = segment-by-segment, `1` = end-to-end).
  - `F`: Fragmentation indicator (`1` = subsequent fragment; ignore for marking counters).
  - `W`: Direction (`1` = forward, `0` = backward).
  - `R`: Reserved.
- **`Len`:** Length of extended metadata in multiples of 4 bytes.
- **`MetaInfo` (16-bit bitmap):**
  - `bit 0`: 6-byte Timestamp (`16-bit seconds` + `32-bit nanoseconds`) for per-hop one-way delay measurement.
  - `bit 1`: 4-byte Backward-Direction Trigger Control (`DIP Mask`, `SIP Mask`, `P/I/O/V/S/T` flags, and `Period` in seconds).
  - `bit 2`: 4-byte Sequence Number for out-of-order detection and per-packet latency correlation.

## 3. Deployment Scope, Coexistence, and Experimentation

- **Controlled-domain boundary (Sections 2.1, 4-6):** SRH AltMark TLVs MUST only be deployed within a single controlled SRv6 administrative domain. Border nodes MUST prevent AltMark TLV leakage across domain boundaries and strip or reject unauthorized TLVs entering from outside the domain.
- **SRv6 SID integration:** Integrates with SRv6 SID behaviors (RFC 8986); SR nodes that do not support the experimental TLV ignore it per standard SRH TLV handling.
- **Coexistence with RFC 9343:** SRH AltMark can coexist with RFC 9343 in transitional networks, though duplicate simultaneous marking of the same flow SHOULD be avoided.
- **Experiment timeline:** Initial operational and hardware evaluation results are expected within 2 years for review by the Independent Submissions Editor (ISE) and the IETF SPRING Working Group.
- **IANA Considerations (Section 7):** RFC 9947 requires no IANA actions.

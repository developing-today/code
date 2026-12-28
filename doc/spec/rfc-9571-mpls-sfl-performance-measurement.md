# RFC 9571: Extension of RFC 6374-Based Performance Measurement Using Synonymous Flow Labels

## Metadata

- **RFC**: 9571
- **Title**: Extension of RFC 6374-Based Performance Measurement Using Synonymous Flow Labels
- **Published**: May 2024
- **Status**: Proposed Standard (IETF MPLS Working Group, Routing Area)
- **Authors**: S. Bryant (Ed.), G. Swallow, M. Chen, G. Fioccola, G. Mirsky
- **DOI**: `10.17487/RFC9571`
- **Source**: https://www.rfc-editor.org/info/rfc9571/

## 1. Scope and Motivation (Sections 1, 3-6)

RFC 6374 defined packet loss and delay measurement primarily for point-to-point and point-to-multipoint MPLS-TP LSPs, using the loss measurement (LM) message itself as the counter demarcation point. In generic MPLS networks with ECMP, LAG (RFC 7190), multi-core pipelines, or multipoint-to-point (MP2P) LSPs (which lack source addresses), message-based demarcation causes packet accounting errors.

RFC 9571 applies **Synonymous Flow Labels (SFLs, RFC 8957 / RFC 8372)** and Alternate-Marking batching (RFC 9341) to RFC 6374:

- **Loss Measurement (Section 3)**: Data packets are grouped into batches marked with an SFL; after the batch completes and drains, the sender transmits an RFC 6374 Query using the same SFL (`GAL` RFC 5586 + `ACH Type = 0x000A` for Direct Loss Measurement).
- **Single-Packet & Data-Packet Delay Measurement (Sections 4-6)**: Separate SFLs (e.g., `C` and `D` synonymous with loss batch SFL `A`) instrument subsets of live data packets for delay concurrently with loss. Default simplifying rules (Section 6): any system measuring delay **MUST** be able to and configured to measure loss; a delay interval **MUST** finish before its enclosing loss batch finishes; and a second delay batch `D` must last long enough for all packets of the prior delay batch `C` to arrive.
- **Combined Loss/Delay Mode (Section 10)**: Not supported by RFC 9571.

## 2. Multi-Packet Delay Measurement Methods (Sections 7, 8)

RFC 9571 defines three new RFC 6374-based message formats carried over G-ACh (in addition to optional RFC 9341 sampled measurement in Section 8):

1. **Time Bucket Jitter Measurement (`G-ACh 0x0010`, Section 7.1)**: Classifies inter-packet gaps into programmable buckets (`Number of Buckets`, `Interval` in `10 ns` units, and per-bucket packet counts). When configuring buckets via Query, the responder **MUST** return `0` packets per bucket until a full measurement period elapses.
2. **Classic Standard Deviation / Multi-Packet Delay Measurement (`G-ACh 0x0011`, Section 7.2)**: Reports batch count `n`, `Sum of Delays for Batch` (`S`), `Minimum Delay`, `Maximum Delay`, and `Sum of squares of Inter-packet delay` (`SumS`), enabling variance calculation `var = (SumS - S*S/n)/(n-1)` without hardware division.
3. **Average Delay Measurement (`G-ACh 0x0012`, Section 7.4)**: Reports `Number of Packets`, `Time of First Packet`, `Time of Last Packet`, and `Sum of Timestamps of Batch` for RFC 9341 one-way average delay analytics.

## 3. Packet Encapsulation and SFL TLV (Section 9)

- **Label Stack**: `LSP Label | Synonymous Flow Label | GAL | ACH (Type) | Measurement Message (Fixed portion + optional SFL TLV + optional Return Information)`.
- **SFL TLV (`Type = 4`, Section 9.1)**: Carries `MBZ` (zero), `SFL Batch`, `SFL Index`, the `SFL` label (RFC 3032), `Reserved` (zero), and `FEC` (RFC 5036 Section 3.4.1). Required when messages use UDP return (RFC 7876) and **MUST** be included unless the responder is known not to need it (needed when hardware strips the MPLS label stack before OAM handling).
- **Return Information**: Optional for in-band point-to-point LSP responses; otherwise **MUST** be carried (RFC 6374 Return Address TLV or RFC 7876 UDP Return Object).

## 4. Privacy, Security, and IANA Considerations (Sections 11-13)

- **Privacy & Security (Sections 11-12)**: Per-flow SFL granularity can expose flow characteristics; mitigate by encrypting control-plane SFL allocation, rotating SFLs regularly, and using multiple concurrent SFLs. Inherited security considerations from RFC 6374 and RFC 8372 apply.
- **IANA Allocations (Section 13)**:
  - "MPLS Generalized Associated Channel (G-ACh) Types": `0x0010` (Time Bucket Jitter Measurement), `0x0011` (Multi-packet Delay Measurement), `0x0012` (Average Delay Measurement).
  - "MPLS Loss/Delay Measurement TLV Object" (`0-127` range): Type `4` (`Synonymous Flow Label`).

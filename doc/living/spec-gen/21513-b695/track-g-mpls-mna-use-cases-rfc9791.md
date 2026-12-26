# RFC 9791: Use Cases for MPLS Network Action Indicators and Ancillary Data

- **Batch / Track**: `21513-b695` / Track G (`G919-G921`)
- **Primary Source**: RFC 9791 -- _Use Cases for MPLS Network Action Indicators and Ancillary Data_ (T. Saad, K. Makhijani, H. Song, G. Mirsky; IETF MPLS WG; July 2025; Informational)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9791/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Ancillary Data Model

Allocating a dedicated Base Special-Purpose Label (bSPL, RFC 3032) per forwarding feature exhausts a scarce namespace, while Extended SPLs (eSPLs) consume an extra LSE per action. Building on the MNA requirements (RFC 9613) and MNA framework (RFC 9789), RFC 9791 catalogs the core use cases discussed across the IETF MPLS, PALS, and DetNet working groups that require **Network Action Indicators (NAIs)** and **MPLS Ancillary Data** carried either as **in-stack data** (within the label stack) or **post-stack data** (after Bottom of Stack).

## 2. Core MNA Use Cases (Section 2)

| Section | Use Case                            | Problem Solved & MNA Data / Action Role                                                                                                                                                                                                                       | Key References                         |
| ------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| 2.1     | No Further Fast Reroute (NFFRR)     | Prevents multi-FRR forwarding loops (until TTL expiry) when a packet already redirected by Fast Reroute hits a second FRR event on another LSR; MNA marks redirected packets to suppress further FRR.                                                         | RFC 4090, RFC 5286, RFC 7490, TI-LFA   |
| 2.2.1   | In Situ OAM (IOAM)                  | Supports HbH and I2E telemetry across all 5 IOAM Option-Types: Pre-allocated Trace, Incremental Trace, Edge-to-Edge, Proof-of-Transit, and Direct Export (DEX, where trigger packets export telemetry out-of-band without carrying collected data in-packet). | RFC 9197, RFC 9326                     |
| 2.2.2   | Alternate Marking Method (AMM)      | Hybrid packet-loss and packet-delay measurement over MPLS as an MNA alternative to the Synonymous Flow Label (SFL) framework.                                                                                                                                 | RFC 7799, RFC 8957, RFC 9341, RFC 9342 |
| 2.3     | Network Slicing (NRP Selector)      | Carries an **NRP Selector** mapping packets onto an RFC 9543 Network Resource Partition (NRP) Policy so shared-link LSRs enforce per-slice next-hop selection, scheduling, and drop policies.                                                                 | RFC 9543, `draft-ietf-teas-ns-ip-mpls` |
| 2.4     | NSH-Based Service Function Chaining | Extends label-stack NSH emulation (RFC 8595) to carry fixed or variable-length NSH Context Headers (e.g., Flow ID from RFC 9263 for SFF/SF load balancing).                                                                                                   | RFC 8300, RFC 8595, RFC 9263           |
| 2.5     | Network Programming (`FUNC::ARGs`)  | Encodes a function pointer and arguments inside the MPLS transport header to provide the MPLS equivalent of SRv6 `FUNC::ARG` network programming.                                                                                                             | RFC 8986                               |

## 3. Coexistence Requirements (Sections 3 and 4)

### 3.1 Backward Compatibility with Existing Post-Stack Headers

Any MNA solution addressing these use cases MUST coexist cleanly with deployed MPLS L2/L3 services and their established post-BoS first-nibble conventions:

- **Pseudowire Control Word (PW CW)**: First nibble `0b0000` (`0x0`) after BoS for payload disambiguation, sequencing, and fragmentation (RFC 4385, RFC 5085).
- **MPLS Generic Associated Channel (G-ACh)**: First nibble `0b0001` (`0x1`) after BoS for PW/LSP/section OAM control channels (RFC 5586, RFC 7212).
- **BIER over MPLS**: First nibble `0b0101` (`0x5`) after BoS (RFC 8296).
- **Deterministic Networking (DetNet)**: Uses MPLS label stack with DetNet Control Word (`0x0`, RFC 8964) and DetNet Associated Channel Header (`0x1`, RFC 9546) per RFC 8655.

### 3.2 Concurrent Multi-Use-Case Composition

Multiple MNA use cases MUST be able to coexist in the same MPLS packet, carrying combined in-stack and/or post-stack ancillary data (for example, combining **IOAM** telemetry with an **NRP Selector** to verify that a Network Slice meets its Service Level Objectives along the transport path).

## 4. Aspirational Use Cases Under Continued Discussion (Appendix A)

1. **Generic Delivery Functions (GDF)**: IPv6-Extension-Header-style functions (such as Generic Fragmentation Header) carried as a list of GDF headers inside the MNA post-stack data block.
2. **Delay Budgets for Time-Bound Applications**: Complements SR-MPLS path selection with per-packet scheduling deadlines for IEEE 802.1 TSN / DetNet bounded-latency flows.
3. **Stack-Based Latency Control**: Ingress LSR pushes a FIFO stack of synchronized per-router local deadlines (Top of Stack = first router, BoS = last router, monotonically non-decreasing) in ISD or PSD so transit LSRs schedule packets without per-flow admission state.

## 5. IANA, Security, and Conformance Checks

- **IANA Considerations**: RFC 9791 has no IANA actions.
- **Security Considerations**: Inherits all security considerations from Section 7 of RFC 9789; concrete solution specifications for individual use cases SHOULD undergo early security expert review (ideally during Working Group Last Call).
- **Conformance Checks**:
  1. Confirm MNA encodings support concurrent composition of at least two independent actions (e.g., IOAM + NRP Selector) in a single packet.
  2. Confirm post-stack MNA solutions preserve coexistence with PW CW (`0b0000`), G-ACh/DetNet ACH (`0b0001`), and BIER (`0b0101`).
  3. Confirm NFFRR marking suppresses secondary FRR redirection without altering non-FRR forwarding.

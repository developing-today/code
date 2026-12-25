# Research Supplement: RFC 3168 -- The Addition of Explicit Congestion Notification (ECN) to IP

- **Batch / Track / Cells**: `21513-b464` / Track B (TCP/IP & Transport Standards) / `B616-B618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: K. Ramakrishnan, S. Floyd, and D. Black, _The Addition of Explicit Congestion Notification (ECN) to IP_, RFC 3168, Standards Track, September 2001 (obsoletes RFC 2481; updates RFC 2474, RFC 2401, RFC 793).
  - RFC Editor: <https://www.rfc-editor.org/info/rfc3168/>
  - IETF Datatracker history: <https://datatracker.ietf.org/doc/rfc3168/history/>
  - Archival PDF: <https://docbox.etsi.org/reference/IETF/RFC/RFC3168.pdf>

## 1. Purpose and Architectural Motivation

Before ECN, IP routers signaled incipient congestion solely by dropping packets, forcing transport protocols such as TCP to detect congestion via duplicate ACKs or retransmission timeouts (RTOs). RFC 3168 defines an end-to-end congestion notification mechanism across IP (IPv4 and IPv6) and TCP so that Active Queue Management (AQM) routers can mark ECN-capable packets instead of dropping them, avoiding retransmission delays and head-of-line blocking while preserving TCP's congestion-control response.

## 2. IP Header ECN Field (2-Bit Codepoints)

RFC 3168 allocates the two least-significant bits (bits 6 and 7) of the IPv4 DS/ToS byte and the IPv6 Traffic Class field as the **ECN field**, defining four codepoints:

| Binary | Name      | Meaning                                                                                             |
| ------ | --------- | --------------------------------------------------------------------------------------------------- |
| `00`   | `Not-ECT` | Packet is not using ECN; congested routers drop it.                                                 |
| `10`   | `ECT(0)`  | ECN-Capable Transport codepoint 0 (recommended default when only one ECT value is used).            |
| `01`   | `ECT(1)`  | ECN-Capable Transport codepoint 1 (treated equivalently to `ECT(0)` by routers).                    |
| `11`   | `CE`      | Congestion Experienced; set by an AQM router on an `ECT(0)` or `ECT(1)` packet instead of dropping. |

Key IP-layer invariants:

- Routers treat `ECT(0)` and `ECT(1)` equivalently and may overwrite either with `CE` (`11`), never reverting `CE` back to `ECT` and never marking `Not-ECT` (`00`) packets as `CE`.
- When a router's queue is completely full, it drops arriving packets regardless of ECN capability.
- **Fragmentation and reassembly (Section 5.3)**: Reassembly must not lose congestion indications; if any fragment of a packet carries `CE`, the reassembled packet must preserve `CE` (or be dropped if invalidly combined with `Not-ECT`).

## 3. TCP Header Flags and Handshake / Feedback Loop

RFC 3168 assigns two bits in the TCP header flags field:

- **ECE (ECN-Echo, bit 9)**
- **CWR (Congestion Window Reduced, bit 8)**

### 3.1 Connection Setup (ECN Negotiation)

1. The initiating host sends an **ECN-setup SYN** with both `ECE` and `CWR` set.
2. An ECN-capable responder replies with an **ECN-setup SYN-ACK** with `ECE` set and `CWR` cleared.
3. Under RFC 3168 Section 6.1.1, hosts **MUST NOT** set `ECT` in the IP header of `SYN` or `SYN-ACK` packets (later relaxed experimentally in RFC 8311 / ECN++ drafts).

### 3.2 Congestion Echo and Window Reduction

1. When a TCP receiver receives a data segment whose IP header carries `CE`, it sets `ECE` on subsequent ACK segments.
2. The receiver continues setting `ECE` on ACKs until it receives a data segment from the sender with `CWR` set, ensuring reliable congestion signaling even if ACKs are lost.
3. Upon receiving an ACK with `ECE`, the TCP sender reacts equivalently to a single packet loss (halving `cwnd` and updating `ssthresh`, at most once per round-trip time) and sets `CWR` on the next new data segment to acknowledge the reduction.
4. Under RFC 3168 Section 6.1.5, retransmitted TCP packets and pure ACKs do not carry `ECT`.

## 4. Specification and Design Takeaways for Spec-Gen

- **Once-per-RTT response discipline**: State machines consuming `ECE` must gate congestion-window reduction to at most one reduction per RTT window to avoid collapsing throughput when multiple packets in a single flight are marked `CE`.
- **Two-bit ECT nonce design**: Defining both `ECT(0)` and `ECT(1)` enabled the 1-bit ECN nonce mechanism (later explored in RFC 3540) and laid the groundwork for differentiated congestion signaling (e.g., L4S / Accurate ECN).
- **Middlebox and tunnel semantics**: IP-in-IP encapsulation and IPsec tunnels require explicit copy/propagation rules (Section 9) so inner and outer ECN bits neither leak covert channels nor silently drop congestion marks.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm codepoints (`00`/`10`/`01`/`11`), TCP flags (`ECE`/`CWR`), and handshake rules against RFC 3168.
- Confirm additive-only scope under `doc/20261220231502_research_supplement-rfc3168-explicit-congestion-notification/README.md`.

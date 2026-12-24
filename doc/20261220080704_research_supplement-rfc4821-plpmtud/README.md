# Research Supplement: RFC 4821 -- Packetization Layer Path MTU Discovery (PLPMTUD)

- **Batch / Track**: `21513-b450` / Track B (`B598-B600`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - M. Mathis, J. Heffner, _Packetization Layer Path MTU Discovery_, RFC 4821 (Standards Track, March 2007), `https://www.rfc-editor.org/info/rfc4821/`
  - Datagram extension context: RFC 8899 (DPLPMTUD), `https://www.rfc-editor.org/info/rfc8899/`

## 1. Motivation: Overcoming ICMP Black Holes

Classical Path MTU Discovery (RFC 1191 for IPv4, RFC 8201 for IPv6) relies on routers returning ICMP "Packet Too Big" (PTB) messages when a packet with Don't Fragment (`DF`) set exceeds a link MTU. In real networks, firewalls and middleboxes frequently filter ICMP PTB messages, causing silent **ICMP black holes** where connections stall.

RFC 4821 specifies **Packetization Layer Path MTU Discovery (PLPMTUD)**, which discovers the effective Path MTU (`eff_pmtu`) directly inside the transport/packetization layer (such as TCP or SCTP) by sending probe packets of increasing sizes and observing transport-layer delivery acknowledgments rather than depending solely on ICMP.

## 2. State Variables and Probing Mechanics

PLPMTUD searches for the largest deliverable packet size using three core state variables:

- **`eff_pmtu`**: Current effective Path MTU used for regular packetization.
- **`search_low`**: The smallest useful probe size minus one; the network is expected to deliver packets up to `search_low`.
- **`search_high`**: The greatest useful probe size (bounded by per-protocol and per-route upper limits).

### Probe Outcomes and Transitions

- **Probe Success**: Probe is acknowledged; set `search_low = probe_size`, and if `probe_size > eff_pmtu`, raise `eff_pmtu = probe_size`.
- **Probe Failure (Isolated Loss)**: When _only_ the probe is lost (other packets succeed), treat it as a Path MTU ceiling rather than congestion -- do **not** trigger congestion-window reduction, and set `search_high = probe_size - 1`.
- **Inconclusive**: When the probe is lost alongside other packets in the leading/trailing windows, treat as ordinary network loss rather than an MTU bound; if timeout-based failure occurs, RFC 4821 recommends waiting 5x the normal probe retry interval.
- **Black-Hole Detection**: Detecting persistent loss at `eff_pmtu` triggers fallback to a smaller safe MTU and re-verification.

## 3. Layering and Specification Relevance

- **Avoiding Host Fragmentation**: Packetization layers SHOULD avoid emitting packets requiring IP fragmentation; PLPMTUD keeps segments cleanly within the verified path MTU.
- **Datagram Generalization**: RFC 4821's probe-and-verify model directly underpins modern Datagram PLPMTUD (RFC 8899) used by QUIC and DTLS/SCTP transports.

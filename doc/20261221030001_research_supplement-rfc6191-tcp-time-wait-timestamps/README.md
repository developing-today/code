# Research Supplement: RFC 6191 (BCP 159) -- Reducing the TIME-WAIT State Using TCP Timestamps

- **Batch**: `21513-b471` (`offset-producer-seat`, Track B, cells `B625-B627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: F. Gont, _Reducing the TIME-WAIT State Using TCP Timestamps_, RFC 6191 / BCP 159, IETF TCPM Working Group, April 2011 (`https://www.rfc-editor.org/info/rfc6191/`, DOI `https://doi.org/10.17487/RFC6191`)
- **Supporting References**: RFC 793 (TCP), RFC 1122 (Host Requirements), RFC 1323 / RFC 7323 (TCP Extensions for High Performance / PAWS)

## 1. Scope and Problem Statement

RFC 6191 (BCP 159) specifies a Best Current Practice algorithm for processing incoming TCP `SYN` segments that match an existing connection four-tuple currently in the `TIME-WAIT` state. In standard TCP (RFC 793 and RFC 1122), a connection that performs an active close remains in `TIME-WAIT` for `2 * MSL` (two Maximum Segment Lifetimes) to prevent old duplicate segments from corrupting a new incarnation of the same connection and to ensure reliable receipt of the final `ACK`.

On high-connection-rate servers and NAT gateways, retaining `TIME-WAIT` state for `2 * MSL` can exhaust ephemeral port space or cause legitimate rapid reconnection attempts between the same peer endpoints to be dropped or delayed. RFC 6191 modifies **only** the handling of incoming `SYN` segments for connections in `TIME-WAIT`; processing in all other TCP states remains unchanged.

## 2. Incoming SYN Processing in TIME-WAIT (Section 2)

When a TCP endpoint receives a `SYN` segment (without `ACK` or `RST`) matching a connection in `TIME-WAIT`, RFC 6191 leverages TCP Timestamps (RFC 1323 / RFC 7323) and the Protection Against Wrapped Sequences (PAWS) comparison to decide whether the `SYN` represents a fresh incarnation rather than a delayed duplicate:

1. **Timestamp presence check**: If the connection in `TIME-WAIT` negotiated TCP timestamps and the incoming `SYN` carries a TCP Timestamp option (`TSopt`), compare the incoming `SEG.TSval` against the stored `TS.Recent` from the previous incarnation.
2. **Monotonicity / PAWS acceptance**: If `SEG.TSval >= TS.Recent` (accounting for 32-bit modular arithmetic as defined for PAWS) -- or if `TS.Recent` has expired past the PAWS validity window -- the `SYN` is recognized as belonging to a new incarnation rather than an old duplicate.
3. **Sequence-number continuity**: When accepting the new `SYN` and recycling the `TIME-WAIT` TCB, the responder selects an Initial Sequence Number (ISN) strictly greater than the highest sequence number used by the previous incarnation (`RCV.NXT` / `SND.NXT` continuity), preventing delayed segments from the previous incarnation from falling inside the new receive window.
4. **Fallback when timestamps are absent or fail check**: If timestamps were not negotiated or `SEG.TSval < TS.Recent`, the endpoint falls back to standard RFC 793 / RFC 1122 `TIME-WAIT` handling (ignoring/dropping the `SYN` or sending an `ACK` as appropriate) rather than prematurely recycling the TCB.

## 3. Interaction with Timestamp and ISN Generation (Sections 3--4)

RFC 6191 analyzes interoperability with two classes of host implementation choices:

- **Timestamp generation algorithms (Section 3)**:
  - **Monotonic per-host clock**: Works cleanly with `TIME-WAIT` recycling because successive incarnations from the same peer carry non-decreasing `TSval` values.
  - **Randomized per-connection timestamp offsets (e.g., per-tuple hash offsets)**: Compatible with RFC 6191 as long as the offset is deterministic per `(local IP, local port, remote IP, remote port)` four-tuple (plus secret key), so a new incarnation on the same four-tuple continues the same monotonic clock line. Purely random per-connection offsets break the `SEG.TSval >= TS.Recent` check approximately half the time.
- **ISN generation algorithms (Section 4)**:
  - When a `TIME-WAIT` connection is recycled, the host must ensure the new ISN advances beyond the prior incarnation's final sequence number (`SND.NXT`), even when using randomized ISN algorithms (such as RFC 6528 / Silbersack hash-based ISNs), to uphold duplicate-segment rejection.

## 4. Edge Cases and Security Considerations (Section 5 & Appendix A)

- **System reboot (Appendix A.1)**: After a peer reboots, its timestamp clock resets to a lower value than `TS.Recent`, causing incoming `SYN` segments to fail the timestamp check until `TIME-WAIT` naturally expires (`2 * MSL`). This is safe (fail-closed) and prevents stale duplicate confusion across reboots.
- **NAT / shared IPv4 endpoints**: Multiple clients behind a NAT sharing one public IPv4 address have independent timestamp clocks. If two clients reuse the same NAT-mapped source port within `2 * MSL` toward the same server, an incoming `SYN` from a client with a lower clock may be rejected until `TIME-WAIT` expires -- a known operational trade-off that motivates per-client clock hygiene or avoiding aggressive `tcp_tw_recycle`-style global timestamp caching.
- **Security**: Restricting `TIME-WAIT` recycling to `SYN` segments passing both the timestamp check and sequence-number advancement prevents off-path attackers from trivially tearing down `TIME-WAIT` state or injecting stale segments into a reincarnated connection.

## 5. Relevance to Specification and Network-Stack Testing

For protocol spec-generation and conformance test suites (`developing-today/code`), RFC 6191 defines a crisp state-transition boundary:

- Verify that `SYN` with `SEG.TSval >= TS.Recent` transitions out of `TIME-WAIT` into `SYN-RECEIVED` with an ISN strictly above the prior `SND.NXT`.
- Verify that `SYN` with `SEG.TSval < TS.Recent` (within PAWS validity) does **not** recycle the `TIME-WAIT` TCB.
- Verify that non-`TIME-WAIT` states are completely unaffected by RFC 6191 logic.

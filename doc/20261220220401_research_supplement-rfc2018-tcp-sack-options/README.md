# Research Supplement: IETF RFC 2018 -- TCP Selective Acknowledgment Options

- **Batch / Track**: `21513-b462` / Track B (`B613-B615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - M. Mathis, J. Mahdavi, S. Floyd, A. Romanow, "TCP Selective Acknowledgment Options", IETF RFC 2018 (Standards Track / Proposed Standard, October 1996; obsoletes RFC 1072): https://www.rfc-editor.org/info/rfc2018/

## 1. Motivation and Two-Option Architecture

Under cumulative TCP acknowledgments alone, multiple packet losses within a single flight window force either one retransmission per round-trip time or unnecessary retransmission of already-received segments. RFC 2018 defines two TCP options:

1. **`SACK-Permitted` option**: Sent in a `SYN` segment to signal that the endpoint supports receiving and processing SACK options once the connection is established.
2. **`SACK` option (TCP option kind `5`)**: Sent over an established connection (after `SACK-Permitted` negotiation) carrying full 32-bit sequence-number block edges (`Left Edge`, `Right Edge`) that identify contiguous blocks of non-contiguous, out-of-order data currently queued at the receiver.

## 2. Cumulative ACK Independence and Advisory Semantics

- **Cumulative ACK unchanged**: The SACK option never alters the semantics of the TCP header's cumulative `Acknowledgment Number` field; missing holes are permanently closed only when the left window edge advances.
- **Receiver reneging (Section 8)**: SACK blocks are strictly advisory -- a data receiver may subsequently drop (renege on) previously SACKed out-of-order data under memory pressure.
- **Sender buffer and RTO invariants**:
  - The data sender MUST NOT dequeue or free a segment's transmit buffer until the cumulative `Acknowledgment Number` advances past it.
  - On a retransmission timeout (RTO), the sender MUST retransmit the segment at the left edge of the window regardless of whether any SACKed state was previously recorded.

## 3. Fairness and Protocol Ecosystem

- RFC 2018 preserves congestion-control fairness so legacy non-SACK TCP implementations are not unfairly starved when competing with SACK-capable flows.
- Later specifications build directly on RFC 2018, including D-SACK (RFC 2883) for reporting duplicate segments and RFC 6675 for conservative SACK-based loss recovery.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No transport or network stack source files are modified.

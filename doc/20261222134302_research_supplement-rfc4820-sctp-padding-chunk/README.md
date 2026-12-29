# Research Supplement: RFC 4820 -- Padding Chunk and Parameter for SCTP

- **Track / Cells**: Track B (`B715-B717`)
- **Batch**: `21513-b538` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: M. Tuexen, R. Stewart, and P. Lei, "Padding Chunk and Parameter for the Stream Control Transmission Protocol (SCTP)", IETF RFC 4820, March 2007 (`https://www.rfc-editor.org/rfc/rfc4820`, `https://datatracker.ietf.org/doc/html/rfc4820`)

## 1. Executive Summary

RFC 4820 defines two simple, backward-compatible SCTP wire extensions: the **Padding Chunk (`PAD`, chunk type `0x84`)** and the **Padding Parameter (`0x8005`)**. Both allow an SCTP sender to inflate a packet (for example, an `INIT` or `HEARTBEAT` packet) to an exact target byte size so that **Packetization Layer Path MTU Discovery (PLPMTUD, RFC 4821 / RFC 8899)** can probe path MTU ceilings reliably without sending user payload data or triggering spurious error reports on legacy peers.

## 2. Wire Format and Skip-Without-Error Semantics

Both the `PAD` chunk and the Padding Parameter deliberately set their highest two type bits to `10` (`0x80` mask in SCTP), which instructs any SCTP receiver that does not recognize the extension to **silently skip the chunk or parameter and continue processing the remainder of the packet** without returning an `ERROR` (`Unrecognized Chunk Type` / `Unrecognized Parameters`):

1. **Padding Chunk (`PAD`)**:
   - **Chunk Type**: `0x84` (decimal `132`; upper bits `10` = skip and do not report).
   - **Chunk Flags**: `0x00` (set to zero by sender, ignored by receiver).
   - **Chunk Length**: `4 + N` bytes (minimum 4 bytes; sender MAY append arbitrary zero-filled padding data, padded to a 4-byte boundary per standard SCTP chunk rules).
   - **Receiver behavior**: Silently discard the `PAD` chunk; MUST NOT generate an `ERROR` or `ABORT`.
2. **Padding Parameter**:
   - **Parameter Type**: `0x8005` (upper bits `10` = skip and do not report).
   - **Parameter Length**: `4 + N` bytes (used inside `INIT` chunks to pad handshake packets when probing path MTU at association startup).
   - **Receiver behavior**: Silently ignore the parameter.

## 3. Role in PLPMTUD (RFC 4821 / RFC 8899) and Traffic Analysis

- **Probing without `DATA` risk**: Bundling a `HEARTBEAT` chunk with a `PAD` chunk lets an SCTP endpoint send an IP-don't-fragment (`DF`) probe of exact size `L` bytes. If the path supports `L`, the peer replies with `HEARTBEAT ACK`; if dropped silently by a black-hole router, no user `DATA` retransmission is needed.
- **No negotiation required**: Because the `10` high-bit rule guarantees silent skip by RFC 4960/9260 compliant peers, senders can emit `PAD` chunks without waiting for explicit capability negotiation during `INIT`/`INIT ACK`.
- **Zero-fill hygiene**: Senders SHOULD fill `Padding Data` with zero bytes (`0x00`) to avoid leaking uninitialized kernel or heap memory onto the wire.

## 4. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 4820 URLs resolve and chunk/parameter type codes (`0x84`, `0x8005`) match the IETF specification.

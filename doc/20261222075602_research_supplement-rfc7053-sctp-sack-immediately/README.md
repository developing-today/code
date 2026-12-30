# Research Supplement: RFC 7053 -- SACK-IMMEDIATELY Extension for SCTP

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track B (`B703-B705`)
- **Primary Standard**: IETF RFC 7053 (November 2013), _SACK-IMMEDIATELY Extension for the Stream Control Transmission Protocol_
- **Related Standards**: RFC 9260 (SCTP), RFC 8260 (SCTP Stream Schedulers and `I-DATA` Chunk)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Standard SCTP (RFC 9260 Section 6.2) uses **delayed acknowledgments**: a receiver normally generates a `SACK` chunk for every **second** incoming packet containing `DATA` chunks, or upon expiry of the delayed-ACK timer (`SACK.delay`, typically `200 ms`). For request-response protocols, low-rate telemetry, or the final packet of a burst (tail packet), waiting up to `200 ms` for a delayed `SACK` inflates round-trip latency, delays congestion-window (`cwnd`) growth, and slows tail-loss recovery. RFC 7053 defines the **`I` (Immediate) bit** in `DATA` (and `I-DATA`) chunk flags so the **sender** can explicitly request an immediate `SACK` from the receiver.

## 2. Wire Format (`DATA` / `I-DATA` Chunk Flags)

In RFC 9260 `DATA` chunks (`Type = 0x00`), the 8-bit `Flags` field assigns the low 4 bits as follows:

| Bit Mask     | Flag                               | Meaning                                                                         |
| :----------- | :--------------------------------- | :------------------------------------------------------------------------------ |
| `0x01` (`E`) | Ending fragment                    | Last fragment of a user message                                                 |
| `0x02` (`B`) | Beginning fragment                 | First fragment of a user message                                                |
| `0x04` (`U`) | Unordered                          | Bypass stream sequence ordering                                                 |
| `0x08` (`I`) | **Immediate (`SACK-IMMEDIATELY`)** | **RFC 7053**: Receiver SHOULD send `SACK` without waiting for delayed-ACK timer |

- **No Capability Negotiation Required**: Because RFC 4960 / RFC 9260 requires receivers to ignore reserved flag bits they do not understand, RFC 7053 is **100% wire-backward-compatible** without an `INIT` Supported Extensions parameter. A legacy receiver simply ignores the `I` bit and falls back to normal delayed SACK timing.

## 3. Sender and Receiver Normative Rules

### 3.1 Receiver Rules (RFC 7053 Section 4)

- When a receiver processes a packet containing at least one `DATA` (or `I-DATA`) chunk with the `I` bit set (`flags & 0x08 != 0`), it **SHOULD** transmit a `SACK` chunk immediately (suppressing the delayed-ACK timer for that packet) once all chunks in the packet have been processed.
- The receiver MUST NOT emit multiple `SACK` chunks for a single incoming packet even if several bundled `DATA` chunks in that packet have the `I` bit set.

### 3.2 Recommended Sender Triggers (RFC 7053 Section 5)

RFC 7053 recommends setting the `I` bit sparingly to avoid negating the bandwidth savings of delayed SACKs:

1. **Application-Requested (`SCTP_SACK_IMMEDIATELY`)**: Socket API flag (`sinfo_flags` / `snd_flags`) allowing latency-sensitive RPC applications to mark the final message of a request.
2. **Shutdown Pending**: When the association is in `SHUTDOWN-PENDING` and the sender is draining its final queued `DATA` chunks.
3. **Send Buffer Empty / Tail Packet**: Optionally on the last `DATA` chunk of a flight when no more data is queued and `flightsize` is small (accelerating tail-loss detection).
4. **Zero-Window Probing**: When probing a peer's `a_rwnd == 0` to elicit a prompt window update.

## 4. Implementation & Audit Checklist for Spec-Gen

- Mask `DATA`/`I-DATA` flags with `0x08` (`I` bit) during packet processing and coalesce to **at most one** immediate `SACK` per received SCTP packet.
- Do NOT gate `I`-bit emission on `INIT` extension negotiation; rely on RFC 9260's ignore-unknown-flags rule for interoperability.
- Expose per-message `SCTP_SACK_IMMEDIATELY` flag in socket/transport send options rather than setting `I` unconditionally on every bulk-transfer `DATA` chunk.
- Ensure immediate `SACK` emission still respects SCTP bundling rules (bundling `SACK` ahead of outgoing `DATA` when bidirectional traffic is queued).

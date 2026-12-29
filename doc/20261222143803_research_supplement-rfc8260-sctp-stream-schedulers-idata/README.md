# Research Supplement: RFC 8260 -- SCTP Stream Schedulers and User Message Interleaving (`I-DATA`)

- **Batch**: `21513-b540` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B718-B720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8260, _Stream Schedulers and User Message Interleaving for the Stream Control Transmission Protocol_ (R. Stewart, M. Tuexen, S. Loreto, R. Seggelmann, November 2017): <https://www.rfc-editor.org/info/rfc8260/>
  - IETF RFC 8831, _WebRTC Data Channels_ (requiring RFC 8260 for large-message interleaving): <https://www.rfc-editor.org/info/rfc8831/>

## 1. Problem Solved: Sender-Side Head-of-Line Blocking Across Streams

In base SCTP (RFC 4960 / RFC 9260), fragmented user messages use `DATA` chunks that rely on consecutive Transmission Sequence Numbers (TSNs) to reassemble fragments. Consequently, once a sender begins transmitting a large fragmented message on stream `A`, it cannot transmit messages from stream `B` until every fragment of `A`'s message has been assigned a TSN -- causing sender-side head-of-line blocking and preventing large messages from sharing bandwidth fairly with latency-sensitive small messages. RFC 8260 resolves this by introducing the **`I-DATA` chunk** and a pluggable suite of **SCTP stream schedulers**.

## 2. The `I-DATA` Chunk and Interleaving Semantics

- **Cross-stream interleaving only**: `I-DATA` allows interleaving fragments of user messages sent on **different** streams; it explicitly does **not** allow interleaving multiple ordered or unordered messages on the **same** stream.
- **Independent 32-bit counters**: Instead of a 16-bit Stream Sequence Number (SSN), `I-DATA` carries a 32-bit **Message Identifier (`MID`)** (using RFC 1982 serial number arithmetic with `SERIAL_BITS = 32`), maintaining two independent counters per outgoing stream: one for ordered messages and one for unordered messages.
- **Fragment Sequence Number (`FSN`)**: When the `B` (Beginning) bit is set, the trailing 32-bit field carries the Payload Protocol Identifier (`PPID`). For subsequent fragments (`B = 0`), that field carries the 32-bit `FSN` starting at `0` and incrementing by `1` per fragment until the final fragment (`E = 1`), allowing arbitrarily large messages without TSN contiguity.
- **Flags**: Retains `I` (Immediate SACK, RFC 7053), `U` (Unordered), `B` (Beginning), and `E` (Ending) bits.

## 3. Standardized Stream Schedulers

RFC 8260 defines six stream scheduler algorithms selectable via the socket API (`SCTP_STREAM_SCHEDULER` / `SCTP_STREAM_SCHEDULER_VALUE`):

| Constant         | Scheduler                | Behavior                                                                                                                     |
| ---------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| `SCTP_SS_FCFS`   | First-Come, First-Served | Sends messages strictly in application submission order (baseline default).                                                  |
| `SCTP_SS_RR`     | Round-Robin              | Cycles across outgoing streams per message (or per fragment when `I-DATA` is negotiated).                                    |
| `SCTP_SS_RR_PKT` | Round-Robin per Packet   | Bundles only `DATA`/`I-DATA` chunks from a single stream into each packet, limiting single-packet loss impact to one stream. |
| `SCTP_SS_PRIO`   | Priority-Based           | Strict priority scheduling per stream (`0` = highest priority; higher numeric value = lower priority).                       |
| `SCTP_SS_FB`     | Fair Bandwidth           | Accounts for message lengths across streams to equalize capacity utilization (greatly improved by `I-DATA` interleaving).    |
| `SCTP_SS_WFQ`    | Weighted Fair Queueing   | Allocates proportional capacity across streams according to per-stream configurable weights.                                 |

## 4. Engineering Takeaways (WebRTC & Multi-Stream Transports)

1. Always negotiate `I-DATA` (`RFC 8260`) when multiplexing bulk transfers alongside control/signaling channels over SCTP (for example, WebRTC Data Channels per RFC 8831), otherwise a single multi-megabyte transfer stalls all sibling streams.
2. When pairing `SCTP_SS_PRIO` with high-volume high-priority streams, enforce application pacing or prefer `SCTP_SS_WFQ` to prevent starvation of lower-priority streams.

## 5. Primary References

- R. Stewart, M. Tuexen, S. Loreto, R. Seggelmann, _Stream Schedulers and User Message Interleaving for the Stream Control Transmission Protocol_, RFC 8260, November 2017: <https://www.rfc-editor.org/info/rfc8260/>
- R. Jesup, S. Loreto, M. Tuexen, _WebRTC Data Channels_, RFC 8831, January 2021: <https://www.rfc-editor.org/info/rfc8831/>

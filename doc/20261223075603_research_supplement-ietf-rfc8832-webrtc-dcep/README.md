# IETF RFC 8832: WebRTC Data Channel Establishment Protocol (DCEP)

## Scope and Context

- **Batch / Track**: `21513-b574` / Track B (`B763-B765`)
- **Primary Specification**: [IETF RFC 8832: WebRTC Data Channel Establishment Protocol](https://www.rfc-editor.org/info/rfc8832/) (R. Jesup, S. Loreto, M. Tuxen, January 2021, Standards Track)
- **IANA Registry**: [Data Channel Establishment Protocol (DCEP) Parameters](https://www.iana.org/assignments/dcep-parameters)

## Protocol Overview and Handshake

DCEP establishes symmetric bidirectional WebRTC data channels over an existing SCTP association using a lightweight two-way handshake (`DATA_CHANNEL_OPEN` -> `DATA_CHANNEL_ACK`):

- **Message Types**: `0x03` (`DATA_CHANNEL_OPEN`), `0x02` (`DATA_CHANNEL_ACK`), with `0x00`, `0x01`, and `0xff` reserved.
- **In-Stream Multiplexing**: All DCEP messages MUST be sent using **ordered** delivery and **reliable** transmission on the **same outgoing SCTP stream** as the data channel's user messages, demultiplexed via a dedicated SCTP Payload Protocol Identifier (PPID).
- **Zero-RTT User Data**: The opening peer MAY begin sending user messages on the channel before `DATA_CHANNEL_ACK` is received.

## Channel Types and Parameters

`DATA_CHANNEL_OPEN` negotiates consistent channel properties -- reliability, ordering, priority, an optional UTF-8 `label`, and an optional UTF-8 `protocol` (referencing the `RFC 6455` WebSocket Subprotocol Name Registry):

- `0x00` `DATA_CHANNEL_RELIABLE` / `0x80` `DATA_CHANNEL_RELIABLE_UNORDERED` (reliability parameter ignored)
- `0x01` `DATA_CHANNEL_PARTIAL_RELIABLE_REXMIT` / `0x81` `DATA_CHANNEL_PARTIAL_RELIABLE_REXMIT_UNORDERED` (reliability parameter = max retransmissions)
- `0x02` `DATA_CHANNEL_PARTIAL_RELIABLE_TIMED` / `0x82` `DATA_CHANNEL_PARTIAL_RELIABLE_TIMED_UNORDERED` (reliability parameter = max lifetime in milliseconds)

## Security Considerations (Section 7)

- **Reliance on Underlying Suite**: DCEP itself provides no privacy, integrity, or authentication; it MUST run inside the DTLS-over-ICE/SCTP security suite (`RFC 8261`, `RFC 8826`, `RFC 8827`).
- **Resource Bounds**: Receivers must safely handle `DATA_CHANNEL_OPEN` messages where variable-length `label` and `protocol` fields reach the maximum 65,535-byte length, as well as peers opening up to the maximum number of data channels.

# RFC 9287: Greasing the QUIC Bit (`grease_quic_bit` Transport Parameter)

- **Batch**: `21513-b258` (`Track E`, cells `E340`-`E342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose: Preventing Ossification of Bit `0x40`

In QUIC v1 (RFC 9000), the second-most significant bit of the first byte of every QUIC packet -- value `0x40`, known as the **QUIC Bit** (Fixed Bit) -- is fixed to `1` to help demultiplex QUIC packets from other protocols sharing a UDP port. Left permanently at `1`, middleboxes and firewalls can ossify around that constant value, blocking future QUIC extensions or versions that want to repurpose the bit.

**RFC 9287** (_Greasing the QUIC Bit_, Proposed Standard, August 2022; Martin Thomson) defines the **`grease_quic_bit`** transport parameter so an endpoint can advertise willingness to accept packets whose QUIC Bit (`0x40`) is cleared to `0`, enabling peers to randomize the bit and keep it viable for future extensions.

## 2. Negotiation and Packet-Clearing Rules

| Rule / Phase                                               | Normative Requirement (RFC 9287 Section 3)                                                                                                                                                                                                                                                                                                             |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Advertising `grease_quic_bit`**                          | An endpoint that advertises `grease_quic_bit` **must** accept packets with the QUIC Bit set to `0`.                                                                                                                                                                                                                                                    |
| **Post-Handshake Clearing**                                | After receiving and processing a peer's `grease_quic_bit` transport parameter, an endpoint **should** set the QUIC Bit to an unpredictable value (unless another negotiated extension assigns specific semantics to the bit) on any subsequent packets (including Initial, Handshake, and Retry packets).                                              |
| **Client Pre-Handshake Clearing (`NEW_TOKEN` 7-Day Rule)** | A client **may** clear the QUIC Bit to `0` on Initial, Handshake, or 0-RTT packets _before_ receiving the server's transport parameters **only if** its Initial packets carry a token received from that server in a `NEW_TOKEN` frame less than `604800` seconds (7 days) earlier on a connection where the server also advertised `grease_quic_bit`. |
| **Server Restraint**                                       | A server **must** clear the QUIC Bit only _after_ processing the client's transport parameters in the current connection; it **must not** remember prior-connection negotiation for a client.                                                                                                                                                          |
| **Stateless Reset**                                        | Endpoints are unlikely to clear the QUIC Bit on Stateless Reset packets because those are emitted after loss of connection state.                                                                                                                                                                                                                      |

## 3. Coexistence with Semantic Extensions and UDP Multiplexing

- **Semantic Extensions (Section 3.2)**: Future QUIC extensions that assign meaning to the QUIC Bit may be negotiated alongside `grease_quic_bit`. Endpoints must negotiate the semantic extension (typically via its own transport parameter) and defer acting on bit values until peer support is confirmed so randomized greased bits are never misinterpreted as signals.
- **RFC 9443 Multiplexing Incompatibility**: RFC 9443 (_Multiplexing Scheme Updates for QUIC_, July 2023) explicitly notes that socket-level UDP demultiplexing (sharing a UDP socket across QUIC, STUN, DTLS, RTP/RTCP, etc.) relies on the Fixed Bit and is **not compatible** with RFC 9287. Endpoints multiplexing protocols on the same UDP socket **must not** advertise `grease_quic_bit`.

## 4. Primary References

- RFC 9287: _Greasing the QUIC Bit_ (August 2022): https://www.rfc-editor.org/info/rfc9287/
- RFC 9443: _Multiplexing Scheme Updates for QUIC_ (July 2023): https://www.rfc-editor.org/info/rfc9443/

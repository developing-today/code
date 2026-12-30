# Research Supplement: RFC 9443 -- Multiplexing Scheme Updates for QUIC

- **Batch**: `21513-b399` (Track B, cells `B529-B531`)
- **Primary Source**: B. Aboba, G. Salgueiro, and C. Perkins, "Multiplexing Scheme Updates for QUIC," RFC 9443, Proposed Standard, July 2023 (updates RFC 7983 and RFC 5764): <https://www.rfc-editor.org/info/rfc9443/>

## 1. Single-Socket Demultiplexing Rules

RFC 9443 updates RFC 7983 (and RFC 5764) so QUIC packets can be multiplexed on the same UDP receiving socket alongside STUN, TURN, ZRTP, DTLS, and SRTP/SRTCP. Demultiplexing inspects the first octet of each incoming packet:

- **`0-3`**: STUN
- **`16-19`**: ZRTP
- **`20-63`**: DTLS
- **`64-79`**: TURN Channel (when the source IP address and port match a responding TURN server)
- **`64-127`**: QUIC (when the source IP address and port do not match a responding TURN server, packets with first octet `64-127` demultiplex unambiguously as QUIC)

## 2. Protocol Compatibility and Security Constraints

- **Incompatibility with QUIC Bit Greasing (RFC 9287)**: Although compatible with QUIC version 2 (RFC 9369), RFC 9443 relies on the QUIC fixed bit (`0x40`) remaining set so packet first octets stay out of the STUN/DTLS ranges. Endpoints using RFC 9443 multiplexing MUST NOT send the `grease_quic_bit` transport parameter.
- **Misclassification Risk**: Incorrect demultiplexing logic can feed packets to the wrong protocol handler; RFC 9443 notes that TLS-within-QUIC (RFC 9001) keys are isolated to QUIC data unless a future QUIC-SRTP keying scheme couples them.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9443 URL resolves.

# IETF RFC 7983: Multiplexing Scheme Updates for DTLS-SRTP

- **Primary Source**: [IETF RFC 7983](https://www.rfc-editor.org/info/rfc7983/) -- _Multiplexing Scheme Updates for Secure Real-time Transport Protocol (SRTP) Extension for Datagram Transport Layer Security (DTLS)_, M. Petit-Huguenin, G. Salgueiro (September 2016, Proposed Standard; updates RFC 5764; updated by RFC 9443)
- **Batch / Track**: `21513-b618` / Track C (`C817-C819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

Section 5.1.2 of RFC 5764 (DTLS-SRTP) originally defined a first-byte demultiplexing rule to separate STUN, DTLS, and RTP/RTCP datagrams arriving on the same UDP 5-tuple. RFC 7983 updates that demultiplexing table to resolve three gaps discovered in real-time deployments:

1. RFC 5764 implicitly allocated codepoints for new STUN methods without recording them in an IANA registry.
2. RFC 5764 did not account for **ZRTP** (RFC 6189) packets sharing the same socket.
3. RFC 5764 did not reserve explicit demultiplexing ranges for **TURN Channel** data messages or align TLS `ContentType` allocations with IANA registries.

## 2. Updated First-Byte Demultiplexing Table (RFC 5764 Section 5.1.2)

When a receiver inspects the first byte (`B`) of an incoming datagram on a multiplexed socket, RFC 7983 mandates the following classification ranges (inclusive):

| First Byte Range (`B`) | Protocol Classification | Notes                                                                      |
| ---------------------- | ----------------------- | -------------------------------------------------------------------------- |
| `0..=3`                | STUN                    | Expanded from `0..=1` in RFC 5764; aligned with IANA STUN Methods registry |
| `16..=19`              | ZRTP                    | Added for RFC 6189 media-path key agreement coexistence                    |
| `20..=63`              | DTLS                    | Covers TLS/DTLS `ContentType` values registered with IANA                  |
| `64..=79`              | TURN Channel            | Covers TURN ChannelData channel numbers (`0x4000..=0x4FFF`)                |
| `128..=191`            | RTP / RTCP              | Standard RTP version 2 (`V=2`, top two bits `10`)                          |

Packets whose first byte falls outside the configured ranges (or does not match an active protocol on the socket) are discarded or passed to future extensions (note that RFC 9443 later updated RFC 7983 and RFC 5764 to also support multiplexing QUIC packets on the same receiving socket).

## 3. IANA Registry Alignment and Security Considerations

- **Registry Governance**: RFC 7983 formalizes IANA registration notes across three registries -- **STUN Methods**, **TLS ContentType**, and **TURN Channel Numbers** -- so future protocol allocations do not accidentally collide in the first-byte dispatch space.
- **Dispatch Hygiene**: Receivers should enforce strict bounds checks on the first byte before invoking protocol-specific parsers, ensuring malformed or unallocated codepoints cannot trigger parser confusion across STUN, DTLS, TURN, ZRTP, and SRTP handlers.

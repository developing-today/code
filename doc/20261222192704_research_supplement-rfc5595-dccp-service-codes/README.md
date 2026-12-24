# RFC 5595: The Datagram Congestion Control Protocol (DCCP) Service Codes

- **Batch**: `21513-b549` (`code-producer-seat`, Track B: `B730-B732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement documents the purpose, demultiplexing model, and operational considerations of DCCP Service Codes defined in RFC 5595 (Proposed Standard, G. Fairhurst, September 2009; updates RFC 4340, later updated by RFC 6335), grounded in:

1. RFC Editor DCCP subject index (RFC 5595 entry): `https://www.rfc-editor.org/subjects/dccp/`.
2. IETF Datatracker RFC 5595 record: `https://datatracker.ietf.org/doc/rfc5595/history/`.
3. Final Internet-Draft published as RFC 5595 (`draft-ietf-dccp-serv-codes-11`): `https://datatracker.ietf.org/doc/html/draft-ietf-dccp-serv-codes-11`.

## Purpose and 32-Bit Namespace

- DCCP ([RFC 4340] Section 8.1.2) defines a **Service Code** as a 4-byte (**32-bit**) value carried in connection setup to describe the application-level service or standard protocol profile (for example, RTP over DCCP) to which a client wishes to connect.
- Because the traditional 16-bit transport port space is too small for unrestricted allocation, DCCP pairs ports with a 32-bit Service Code space to enable simpler allocation policies and allow multiple distinct services to share a single server port number.
- A Service Code identifies the intended application-layer protocol or standard profile, not a minor variant of an application or protocol.

## Demultiplexing and Middlebox Implications

- **Combined port + Service Code demultiplexing**: Incoming DCCP connection requests are demultiplexed using both the destination port and the Service Code, associating each session with its corresponding server application.
- **Middlebox visibility**: Explicitly identifying the application service in the DCCP header assists middleboxes (such as firewalls and NATs) in inspecting or applying policy without relying solely on overloaded port numbers.
- **Integrity protection**: All IPsec modes protect the integrity of the DCCP header, preventing undetected in-network modification of the Service Code field.

## Security and Implementation Considerations

- **Denial-of-service exposure**: Because processing and matching Service Codes on incoming connection requests introduces additional lookup work compared to plain port demultiplexing, implementations must guard against increased CPU or state-exhaustion DoS vectors on unestablished connections.
- **Versioning**: Distinct versions of an application service may be mapped to distinct Service Code values when protocol-level separation is required at connection establishment.

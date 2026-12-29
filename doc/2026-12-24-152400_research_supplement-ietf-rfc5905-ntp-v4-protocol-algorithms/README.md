# IETF RFC 5905: Network Time Protocol Version 4 (NTPv4) Protocol and Algorithms

- Track / Matrix Cells: Track E (E856-E858)
- Batch: 21513-b648 (offset-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.rfc-editor.org/info/rfc5905/ (D. Mills, J. Martin Ed., J. Burbank, W. Kasch, June 2010)
- Related Updates: https://www.rfc-editor.org/info/rfc7822/ (NTPv4 Extension Fields, March 2016)

## Scope and Protocol Overview

RFC 5905 defines Network Time Protocol Version 4 (NTPv4), a Standards Track protocol for synchronizing computer clocks across packet-switched networks. An NTPv4 implementation operates as a primary server (synchronized to a reference clock directly traceable to UTC such as GPS or Galileo), a secondary server, or a client.

## Operating Modes and Associations

RFC 5905 specifies three core protocol variants, each mapped to an association mode describing the relationship between two NTP speakers:

1. Symmetric mode (peer-to-peer synchronization).
2. Client/server mode (hierarchical request/response).
3. Broadcast mode (one-to-many distribution).

Persistent associations are mobilized at startup and remain active until shutdown, whereas dynamic server discovery uses manycast client and manycast server associations (including persistent manycast clients transmitting client mode 3 packets).

## Timescales, Eras, and Clock Precision

RFC 5905 models a timescale as a monotonically increasing binary counter counting seconds and fractional seconds:

- Date vs. running time: event dates represent UTC times (designated with uppercase `T`), while running time is the internal timescale coincident with the synchronization function.
- 32-bit Era Number and 32-bit Era Offset: for mapping between timestamp formats, the seconds counter `s` decomposes into `era = s / 2^32` and `timestamp = s - era * 2^32`, with reconstruction `s = era * 2^32 + timestamp`. Eras are not transmitted on the wire directly and are derived externally when needed.
- Precision (`rho`): clock precision is defined as the running time required to read the system clock in seconds; `rho` is the larger of clock precision and clock resolution.
- Peer/poll architecture: each configured server is paired with a dedicated peer process (receiving messages) and poll process (transmitting messages) feeding the system clock discipline and adjustment processes.

## Relevance to Distributed Systems Design

- Bounded clock error assumptions in distributed protocols (lease expirations, replay windows, causal ordering tie-breakers) must account for NTPv4 clock discipline offsets, frequency offsets (ppm), and era rollover boundaries.
- Security-sensitive deployments should pair NTPv4 with cryptographic authentication (see RFC 8915 Network Time Security) rather than trusting unauthenticated client/server exchanges.

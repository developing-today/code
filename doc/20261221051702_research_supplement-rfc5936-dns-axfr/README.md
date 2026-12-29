# Research Supplement: RFC 5936 -- DNS Zone Transfer Protocol (AXFR)

- **Batch**: `21513-b476` (`code-producer-seat`, Track E: `E631-E633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - E. Lewis and A. Hoenes, Ed., _DNS Zone Transfer Protocol (AXFR)_, IETF RFC 5936, Standards Track, June 2010: https://www.rfc-editor.org/info/rfc5936/
  - DOI: https://doi.org/10.17487/RFC5936

## Overview

RFC 5936 re-specifies the DNS Authoritative Zone Transfer (`AXFR`) protocol originally sketched in RFC 1034 and RFC 1035, providing normative wire-format and transport rules for full-zone synchronization between authoritative DNS servers (complementing DNS NOTIFY in RFC 1996 and incremental transfer IXFR in RFC 1995).

## Protocol Rules and Framing

1. **TCP-Only Transport and Multiplexing**: `AXFR` runs exclusively over TCP (`QR=0`, `OPCODE=0`, `QTYPE=AXFR`). A server MUST reply using the same message ID across all response messages so a client can multiplex multiple concurrent zone transfers or regular queries over a single open TCP connection.
2. **Multi-Message Responses and Header Flags**: An `AXFR` response spans one or more DNS messages. The `TC` (truncation) bit is never set by an `AXFR` server and never read by an `AXFR` client. When `RCODE=0` (no error), the `AA` bit MUST be `1`.
3. **Section Requirements**:
   - **Question Section**: MUST be copied from the query in the first response message (and in any error response); subsequent response messages MAY copy it or leave it empty.
   - **Answer Section**: Carries the zone contents, including registered delegation records and glue records.
   - **Authority Section**: MUST be empty.
   - **Additional Section**: Carries applicable extension records such as EDNS0 (`OPT`) or `TSIG` authentication.

## Relevance to `developing-today/code`

- **Connection-Reuse Correctness**: Assuming a TCP socket belongs exclusively to one `AXFR` session violates RFC 5936; DNS clients and servers should demultiplex responses by message ID and handle multi-message framing cleanly.
- **Authoritative Zone Sync**: When pairing `NOTIFY` + `IXFR` with `AXFR` fallback, enforcing strict section validation (empty Authority section, `AA=1` on `NOERROR`, `TSIG` verification) prevents partial or spoofed zone ingestion.

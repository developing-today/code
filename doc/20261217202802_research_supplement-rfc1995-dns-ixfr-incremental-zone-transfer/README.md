# RFC 1995: Incremental Zone Transfer in DNS (IXFR)

- **Track / Cells**: Track E (`E415`-`E417`)
- **Batch**: `21513-b314` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/info/rfc1995/>
- **Companion Reference**: <https://datatracker.ietf.org/doc/draft-ietf-dnsext-rfc1995bis-ixfr/00/>

## 1. Purpose and Query Structure

RFC 1995 (M. Ohta, August 1996) defines the `IXFR` query type (`QTYPE=251`) to transfer only the differences between an older zone version (`sn_o`) and the server's current zone version (`sn_n`), avoiding the bandwidth and processing overhead of a full `AXFR` transfer when zones change frequently:

- **Client query format**: The secondary (client) sets `QNAME` to the zone apex, `QTYPE=IXFR`, `QCLASS` to the zone class, and places its current `SOA` resource record (carrying serial `sn_o`) in the **Authority** section (`NSCOUNT=1`) of the query message.
- **Server history retention**: An authoritative server may maintain per-version change logs (deleted and added RRsets) across serial transitions. If the server does not retain history back to `sn_o`, or if the incremental diff would exceed the size of a full zone transfer, the server falls back to sending a full `AXFR`-style response.

## 2. Response Framing and State Transitions

In an `IXFR` response, the **Authority** section MUST be empty (`NSCOUNT=0`) and records are delivered in the **Answer** section in strict structural order:

1. **Client already up to date**: If the server's serial `sn_n` is equal to or older than `sn_o` (using RFC 1982 serial number arithmetic), the server returns a single `SOA` record with serial `sn_n`.
2. **UDP fallback trigger**: Over UDP, if the incremental response does not fit in a single UDP datagram, the server returns a single `SOA` record with `sn_n != sn_o` to signal that the client should retry the `IXFR` over TCP. This single-`SOA` retry signal MUST NOT be sent over TCP. Furthermore, the `TC` (truncation) header bit MUST NOT be used in `IXFR` responses, and clients MUST discard responses with `TC` set.
3. **Incremental diff sequence**: Begins with an outer `SOA` (`sn_n`), followed by one or more change pairs. Each pair starts with the older `SOA` (`sn_k`) followed by all records **deleted** in that transition, then the newer `SOA` (`sn_k+1`) followed by all records **added** in that transition. The stream terminates with a final trailing `SOA` (`sn_n`).
4. **Full AXFR fallback sequence**: Begins with `SOA` (`sn_n`), followed directly by non-`SOA` zone records (not a second `SOA`), and terminates with a trailing `SOA` (`sn_n`). Clients distinguish incremental vs. full responses by inspecting the second RR in the Answer section.

## 3. Transport, Security, and Operational Invariants

- **Transport symmetry**: `IXFR` supports both UDP and TCP; the server replies on the same transport used by the client query. Multi-message `IXFR` responses require TCP.
- **Authentication and confidentiality**: Modern deployments authenticate `IXFR` exchanges with TSIG (RFC 8945) and encrypt zone transfers over TLS using XoT (RFC 9103).
- **Atomicity and deletion order**: Within each change chunk, deletions are applied before additions so that replacing an RRset or updating `SOA` serial state leaves no transient duplicates. If a TCP stream terminates before the closing `SOA` (`sn_n`), the client MUST abort and retain its prior zone snapshot (`sn_o`).

## 4. Relevance to Spec-Gen and Protocol Testing

DNS zone-transfer parsers and state machines benefit from explicit specification of `IXFR` framing invariants:

- Distinguishing the 3 valid Answer-section shapes (single `SOA`, `SOA` + `SOA` incremental chunks, `SOA` + non-`SOA` full fallback) prevents silent zone corruption.
- Verifying `NSCOUNT == 0`, `TC == 0`, RFC 1982 serial comparison, and incomplete-stream rollback provides deterministic conformance test cases for authoritative DNS implementations.

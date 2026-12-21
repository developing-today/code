# RFC 1996: A Mechanism for Prompt Notification of Zone Changes (DNS NOTIFY)

- **Batch**: `21513-b312` (`Track E`, cells `E412`-`E414`)
- **Primary Source**: https://www.rfc-editor.org/info/rfc1996/
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Purpose and Server Role Definitions

RFC 1996 (August 1996, P. Vixie) extends RFC 1035 with the `NOTIFY` opcode so authoritative primary name servers can promptly signal secondary servers when a zone changes, reducing convergence latency compared to waiting for the `SOA` `REFRESH` timer to expire.

- **Primary Master**: The single authoritative server at the root of a zone's transfer dependency graph, named in the zone's `SOA` `MNAME` field (and optionally in an `NS` RR).
- **Secondary (Slave)**: An authoritative server listed in the zone's `NS` RRset that obtains zone data via `AXFR` or `IXFR`.
- **Stealth Server**: An authoritative secondary server that retrieves the zone via zone transfer but is intentionally omitted from the zone's `NS` RRset.
- **Notify Set**: The set of servers notified upon zone update. By default, this includes every server in the zone's `NS` RRset except any server named in `SOA` `MNAME`; administrators may override or extend the set (for example, to include stealth secondaries).
- **Acyclic Transfer Graph**: All secondaries must pull from the primary master or from another secondary acting as an intermediate master; loops in the `AXFR`/`IXFR` dependency graph are forbidden.

## 2. Message Format and Transport Behavior

`NOTIFY` reuses the standard DNS message format with the `NOTIFY` opcode:

- **Zero-Filled Unused Fields**: Header fields not explicitly defined for `NOTIFY` must be set to binary zero (`0`), and receivers must ignore messages that violate this rule.
- **Section Counts**: A `NOTIFY` request carries `QDCOUNT > 0`, `ANCOUNT >= 0`, `AUCOUNT >= 0`, and `ADCOUNT >= 0`. When `ANCOUNT > 0`, the answer section supplies an unauthenticated hint of the updated RRset for `<QNAME, QCLASS, QTYPE>`.
- **Retransmission and Non-Blocking TCP**: For UDP `NOTIFY`, reasonable defaults are a 60-second retry interval and up to 5 retransmissions (with additive or exponential backoff). If TCP is used, both sender and receiver must continue serving regular DNS queries even if the TCP `NOTIFY` transaction stalls.
- **Startup and Delay Bounds**: Servers may issue an `SOA` `NOTIFY` on startup for authoritative zones. Any notification delay should never exceed the zone's `SOA` `REFRESH` interval (random delays of 30--60 seconds are typical on LANs for moderate-sized zones).

## 3. Triggering Zone Transfers and Security Notes

Receipt of a `NOTIFY` does not itself transfer zone data; it prompts the secondary to query the master's `SOA` serial (comparing with RFC 1982 serial number arithmetic) and initiate `IXFR` (RFC 1995) or `AXFR` (RFC 5936) if the serial advanced. Because unauthenticated `NOTIFY` messages can be spoofed to synchronize `SOA` queries or provoke unnecessary zone transfers, production deployments restrict `NOTIFY` acceptance to configured master IPs and/or authenticate with TSIG.

## 4. Operational Invariants for Spec-Gen Tooling

- Always populate `also-notify` explicitly for stealth secondaries, since the default Notify Set only enumerates `NS` RRs minus `SOA` `MNAME`.
- Verify that multi-tier secondary topologies form a strict DAG before enabling cascading `NOTIFY` to prevent transfer loops.

# Research Supplement: IETF RFC 4697 (BCP 123) -- Observed DNS Resolution Misbehavior

- **Track / Slice**: Track E (E646-E648)
- **Batch**: `21513-b487` (`offset-producer-seat`)
- **Base Commit**: `9b5080e80b27f93a350d08a10837bb9afd6c20c5`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Larson and P. Barber, _Observed DNS Resolution Misbehavior_, IETF RFC 4697 (BCP 123), Best Current Practice, October 2006, DOI `10.17487/RFC4697` ([RFC Editor](https://www.rfc-editor.org/info/rfc4697/)); updated by RFC 9520 (_Negative Caching of DNS Resolution Failures_)

## 1. Scope and Operational Context

RFC 4697 (BCP 123) catalogs ten recurring DNS resolution misbehaviors observed in production root and TLD server traffic, pairing each failure mode with concrete recommendations for iterative resolvers, stub resolvers, and zone administrators. (Its failure-caching guidance was later expanded and updated by RFC 9520.)

## 2. Catalog of Observed Misbehaviors and Mitigations

| Misbehavior (RFC 4697 Section)                                              | Root Cause & Recommended Mitigation                                                                                                                                                                                                                                                                                                                 |
| --------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Repeated Queries to Lame Servers (2.2)**                                  | Iterative resolvers keep hammering servers that cannot answer for a delegated zone. Implementations performing lame-server caching **MUST** refrain from querying a known lame server for a configurable interval -- a **minimum of 30 minutes** is **RECOMMENDED**.                                                                                |
| **Multi-Level Delegation Indirection (2.3)**                                | Some iterative resolvers give up when resolving out-of-bailiwick `NS` chains across multiple domains. Zone operators should avoid deep indirection by naming at least some authoritative servers **in-bailiwick** (e.g., `ns1.example.com` inside `example.com`).                                                                                   |
| **Aggressive Requerying & Retransmission (2.1, 2.4, 2.5)**                  | Overly aggressive retry schedules (when fetching glue, behind restrictive firewalls, or across parallel recursive servers) amplify traffic spikes. Resolvers should track server RTT/state, penalize non-responsive servers with high response times, and periodically re-probe all authoritative servers rather than locking permanently onto one. |
| **Misconfigured `NS` Records & Zero-TTL `NS` (2.6, 2.7)**                   | Omitting a trailing dot in zone-file `NS` RDATA appends `$ORIGIN` unintentionally, while zero-TTL `NS` records prevent effective delegation caching and drive continuous parent-zone traffic.                                                                                                                                                       |
| **Queries for IPv4-Like Domain Names (2.9)**                                | Applications issuing DNS lookups for raw dotted-quad strings (e.g., `192.0.2.1`) trigger `NXDOMAIN` (`RCODE=3`) responses that require a distinct negative cache entry per IP address, polluting root traffic.                                                                                                                                      |
| **Misdirected Recursive Queries & Unnecessary Dynamic Updates (2.8, 2.10)** | Stub resolvers sending recursive queries to non-recursive authoritative servers should throttle error logging/reporting rather than flooding logs or retrying indefinitely.                                                                                                                                                                         |

## 3. Operational Takeaways

- **Implement bounded failure caching**: Always pair iterative DNS resolution with lame-server and failure-backoff caches (RFC 4697 + RFC 9520) so broken delegations cannot trigger self-inflicted retry storms.
- **Keep authoritative server naming simple**: In-bailiwick `NS` names with proper trailing dots and non-zero TTLs prevent resolver indirection failures and reduce glue-fetch latency.

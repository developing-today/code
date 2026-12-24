# Research Supplement: RFC 7314 -- Extension Mechanisms for DNS (EDNS) EXPIRE Option

- **Batch / Track / Cells**: `21513-b438` / Track E / `E580-E582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - M. Andrews, "Extension Mechanisms for DNS (EDNS) EXPIRE Option", RFC 7314, Independent Stream Experimental, July 2014 (`https://www.rfc-editor.org/info/rfc7314/`, DOI `https://doi.org/10.17487/RFC7314`)
  - Related specifications: RFC 1034 / RFC 1035 (SOA `EXPIRE` timer), RFC 6891 (EDNS(0) OPT pseudo-RR).

## 1. Problem: Stale Zone Expiry in Multi-Tier Secondary Transfers

Under RFC 1034/1035, a zone's SOA `EXPIRE` field tells a secondary server when to stop serving a zone if it cannot contact the primary server. When a secondary server refreshes or transfers a zone from another secondary (a hierarchical or stealth-primary transfer topology) rather than directly from the primary, resetting the downstream secondary's expire timer to the full SOA `EXPIRE` value can keep stale zone data alive indefinitely if two secondaries cross-refresh from each other while the primary is unreachable.

RFC 7314 defines an EDNS(0) option (`EXPIRE`, option code 9) so authoritative servers can communicate the _remaining_ time before expiry rather than only the static SOA `EXPIRE` ceiling.

## 2. Wire Format and Query/Response Semantics

- **Query (`OPT` Record)**: A client or secondary MAY include a zero-length EDNS `EXPIRE` option in any `QUERY`, though in practice it is sent on `SOA`, `AXFR`, and `IXFR` zone-maintenance queries.
- **Primary Server Response**: When authoritative as the primary server for the zone, the server returns a 4-octet EDNS `EXPIRE` option carrying the zone's SOA `EXPIRE` value in seconds (unsigned 32-bit integer in network byte order).
- **Secondary Server Response**: When authoritative as a secondary server, the server returns a 4-octet EDNS `EXPIRE` option carrying the _remaining_ time in seconds until its own local expire timer will fire.
- **Non-Authoritative Server**: Must not synthesize an `EXPIRE` option for zones it does not serve authoritatively.

## 3. Secondary Behavior and Security Considerations

- **Timer Initialization on Transfer/Refresh**: When a secondary performs an `AXFR`, `IXFR`, or `SOA` refresh and receives an EDNS `EXPIRE` option in the response, it SHOULD initialize or cap its local expire timer using the returned value instead of resetting to the full SOA `EXPIRE` field.
- **Operational Visibility**: Exposing the remaining expiry time reveals how long a secondary has been out of communication with its primary. RFC 7314 notes this is generally benign and useful for DNS monitoring systems, while preventing stale data from being served indefinitely across partitioned secondary hierarchies.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.

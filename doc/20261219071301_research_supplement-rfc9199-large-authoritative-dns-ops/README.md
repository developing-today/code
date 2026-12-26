# Research Supplement: RFC 9199 -- Considerations for Large Authoritative DNS Server Operators

- Track: Track E (`E508-E510`)
- Batch: `21513-b384`
- Primary Source: Giovane Moura, Wes Hardaker, John Heidemann, and Marco Davids, _Considerations for Large Authoritative DNS Server Operators_, IETF RFC 9199 (Informational, Independent Submission, March 2022).
- Reference URL: https://www.rfc-editor.org/info/rfc9199/
- Operator Summary: https://labs.ripe.net/author/giovane_moura/unpacking-rfc-9199-considerations-for-large-authoritative-server-operators/

## 1. Purpose and Research Foundation

RFC 9199 distills six empirical DNS measurement studies into operational considerations (C1-C6) for operators of large, globally distributed authoritative DNS infrastructure (such as root servers, ccTLDs, and large commercial authoritative providers).

## 2. The Six Operational Considerations (C1-C6)

1. **C1 -- Deploy Anycast on Every Authoritative Server**: Mixed unicast/anycast NS sets expose resolvers to unicast latency and weaker DDoS absorption. Deploying IP anycast across every authoritative server for a zone improves both global query latency and DDoS resilience.
2. **C2 -- Routing Optimization Matters More Than Site Count**: Expanding raw anycast site count does not guarantee lower latency; well-engineered BGP routing across fewer sites (e.g., 8 well-peered sites) can match much larger footprints. Poor routing causes _anycast polarization_, where large clients effectively reach only a single site; operators should monitor client latency (including via passive TCP measurements).
3. **C3 -- Collect Anycast Catchment Maps**: Adding or re-peering an anycast PoP can shift global traffic unpredictably. Operators can announce a test prefix across production sites and map IPv4 catchments using active probing tools such as Verfploeter (noting IPv6 hitlist scanning limitations) before changing production routing.
4. **C4 -- Employ Two Strategies Under DDoS Stress**: Operators facing volumetric DDoS attacks should prepare complementary traffic-handling strategies (e.g., absorbing locally versus shifting/withdrawing announcements via BGP communities) tailored to attack distribution.
5. **C5 -- Consider Longer TTL Values Whenever Possible**: Caching is the primary driver of sub-millisecond DNS responses and reduces client-to-resolver and resolver-to-authoritative query volume (improving resilience and user privacy), though shorter `A`/`AAAA` TTLs may still be retained where fast DDoS-mitigation failover is required.
6. **C6 -- Account for Parent-vs-Child TTL Differences**: Because delegation records (`NS`, glue `A`/`AAAA`, `DS`) exist at the parent zone while authoritative records live at the child zone, mismatched parent and child TTLs affect cache expiration and rollover behavior and should be coordinated intentionally.

- Primary Source: Giovane Moura, Wes Hardaker, John Heidemann, and Marco Davids, _Considerations for Large Authoritative DNS Server Operators_, IETF RFC 9199 (Informational, Independent Submission, March 2022).

2. **C2 -- Routing Optimization Matters More Than Site Count**: Expanding raw anycast site count does not guarantee lower latency; well-engineered BGP routing across fewer sites (e.g., 8 well-peered sites) can match much larger footprints. Poor routing causes _anycast polarization_, where large clients effectively reach only a single site; operators should monitor client latency (including via passive TCP measurements).

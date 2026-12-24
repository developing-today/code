# Research Supplement: RFC 7535 -- AS112 Redirection Using DNAME

- **Batch**: `21513-b501` (`offset-producer-seat`, Track E `E664-E666`)
- **Primary Source**: J. Abley, B. Dickson, W. Kumari, G. Michaelson, _AS112 Redirection Using DNAME_, IETF RFC 7535, Informational, May 2015 ([RFC Editor](https://www.rfc-editor.org/info/rfc7535/)).
- **Related Standards**: RFC 7534 (AS112 Nameserver Operations), RFC 6672 (DNAME Redirection in the DNS), RFC 6890 (Special-Purpose IP Address Registries), RFC 1035 (Domain Names).

## 1. Motivation: Eliminating Manual Volunteer Reconfiguration

Under the original Direct Delegation AS112 model (RFC 7534 Section 2.1.1), every new DNS namespace that needed to be sinked at AS112 required every volunteer AS112 node operator worldwide to manually update their authoritative nameserver configuration to serve the new empty zone. Because AS112 operators are loosely coordinated, adding or removing sinked zones took months or years and produced inconsistent responses across the anycast cloud.

RFC 7535 solves this scalability bottleneck by introducing **DNAME-based redirection** (RFC 6672) to a single canonical target zone, `EMPTY.AS112.ARPA`, delegated under `.ARPA` with IAB approval (Section 7).

## 2. Design and Protocol Mechanics (Sections 2-3)

1. **AS112 Node Configuration (One-Time)**: Each AS112 node serves `EMPTY.AS112.ARPA` on the dedicated DNAME-redirection anycast service prefixes (`192.31.196.0/24` and `2001:4:112::/48`, per RFC 7534). Crucially, **AS112 nodes themselves never need to implement DNAME**: they simply answer `NXDOMAIN` authoritatively for queries arriving under `EMPTY.AS112.ARPA`.
2. **Parent Zone Redirection**: Whenever a zone administrator (such as IANA or an RIR managing `IN-ADDR.ARPA` or `IP6.ARPA`) wishes to sink a new special-purpose or unallocated subtree at AS112, they publish a `DNAME` record in the parent zone pointing to `EMPTY.AS112.ARPA.`.
3. **Resolver & Stub Compatibility**:
   - DNAME-aware authoritative parent servers and recursive resolvers synthesize a `CNAME` record per RFC 6672 for every queried name below the DNAME owner.
   - Even if an end-host stub resolver does not understand `DNAME`, the synthesized `CNAME` provides a fully compatible resolution path to `EMPTY.AS112.ARPA` and its authoritative `NXDOMAIN`.

## 3. Continuity and Candidate Zones (Sections 4-5)

- **Backward compatibility**: Existing direct-delegation zones (e.g., RFC 1918 reverse zones) continue operating unchanged on `prisoner.iana.org` (`192.175.48.0/24`, `2620:4f:8000::/48`) so legacy deployments remain unaffected.
- **Candidate zones**: Special-purpose IPv4 and IPv6 prefixes cataloged in RFC 6890 (and non-global namespaces like `.HOME` or `.CORP` if ever sinked) can be redirected to `EMPTY.AS112.ARPA` without requiring any operational changes on volunteer AS112 nodes.

## 4. Empirical Compatibility Study (Appendix A)

Before standardizing DNAME redirection for AS112, the authors (notably G. Michaelson / APNIC) conducted a global Internet-wide measurement experiment (October 10-11, 2013) using distributed web advertisements loading four test URLs per user: a unique DNAME URL, a cacheable DNAME URL, a unique non-DNAME control URL, and a static cacheable control URL. The measurements verified that real-world recursive resolvers and stub resolvers handle DNAME + CNAME synthesis reliably at Internet scale.

## 5. References

1. J. Abley, B. Dickson, W. Kumari, G. Michaelson, _RFC 7535: AS112 Redirection Using DNAME_, May 2015: https://www.rfc-editor.org/info/rfc7535/
2. J. Abley, W. Sotomayor, _RFC 7534: AS112 Nameserver Operations_, May 2015: https://www.rfc-editor.org/info/rfc7534/
3. S. Rose, W. Wijngaards, _RFC 6672: DNAME Redirection in the DNS_, June 2012: https://www.rfc-editor.org/info/rfc6672/

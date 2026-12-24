# RFC 6303: Locally Served DNS Zones (BCP 163) Research Supplement

- **Batch**: `21513-b496` (`code-producer-seat`)
- **Track / Cells**: Track E (`E658-E660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 6303 -- Locally Served DNS Zones](https://www.ietf.org/proceedings/83/rfc/rfc6303.txt) (M. Andrews, July 2011; Best Current Practice; DOI `10.17487/RFC6303`)

## 1. Purpose & Motivation

Iterative DNS resolvers and recursive nameservers historically forwarded unanswerable reverse-DNS queries for non-globally-routable address space (RFC 1918 private IPv4, loopback, link-local, documentation prefixes, and ULA IPv6 `D.F.IP6.ARPA` from RFC 4193) to the public DNS root, `IN-ADDR.ARPA`, and sacrificial AS112 nodes. RFC 6303 establishes as a Best Current Practice that resolvers MUST automatically serve authoritative empty zones locally for these well-known reverse zones unless explicitly configured otherwise.

## 2. Default Empty-Zone Construction (RFC 6303 Section 3)

Each automatically synthesized local empty zone contains only an `SOA` record and an `NS` record (producing `NXDOMAIN` for all child queries with a recommended 3-hour negative cache TTL):

- **`NS` target**: RECOMMENDED to default to the zone's own name (with **no** address `A`/`AAAA` records so dynamic `DNS UPDATE` clients discovering the zone via `NS` abort cleanly).
- **`SOA MNAME`**: Defaults to the name of the single `NS` target.
- **`SOA RNAME`**: SHOULD default to `nobody.invalid.` (RFC 2606).
- **Operator override**: Resolver implementations SHOULD allow administrators to override or disable default empty zones (for example, inside disconnected private networks or sites operating genuine internal reverse zones for RFC 1918 subnets).

## 3. IANA Registry & Security Benefit

- **IANA Locally-Served DNS Zones registry**: RFC 6303 establishes an IANA registry seeded with permanently assigned special-use reverse zones (including RFC 1918 `10.IN-ADDR.ARPA`, `16.172.IN-ADDR.ARPA`..`31.172.IN-ADDR.ARPA`, `168.192.IN-ADDR.ARPA`, `127.IN-ADDR.ARPA`, `254.169.IN-ADDR.ARPA`, and IPv6 special-use reverse zones).
- **Security & responsiveness**: Answering locally prevents private-network topology leakage to public AS112/root servers, protects clients from importing unsigned external responses for local address space, and eliminates WAN round-trip timeouts on internal reverse lookups.

## 4. References

- Andrews, M. (2011). _Locally Served DNS Zones_ (RFC 6303 / BCP 163). IETF. https://www.ietf.org/proceedings/83/rfc/rfc6303.txt
- DOI: https://doi.org/10.17487/RFC6303

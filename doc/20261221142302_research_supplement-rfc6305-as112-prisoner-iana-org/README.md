# RFC 6305: "I'm Being Attacked by PRISONER.IANA.ORG!" (AS112) Research Supplement

- **Batch**: `21513-b494` (`code-producer-seat`)
- **Track / Cells**: Track E (`E655-E657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 6305 -- I'm Being Attacked by PRISONER.IANA.ORG!](https://www.rfc-editor.org/info/rfc6305/) (J. Abley, W. Maton, July 2011; Informational; DNSOP Working Group)

## 1. Operational Phenomenon

Network operators and IDS/firewall administrators frequently observe inbound UDP (or TCP) packets from source port `53` originating from `PRISONER.IANA.ORG` (`192.175.48.1`) or `BLACKHOLE-1.IANA.ORG` / `BLACKHOLE-2.IANA.ORG` and mistake them for a DNS-based attack. RFC 6305 explains why this traffic occurs: it consists of legitimate DNS `NXDOMAIN` responses from the global **AS112** anycast sinkhole answering _leaked_ reverse-DNS (`PTR`) queries for private-use IPv4 addresses (RFC 1918: `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`) and link-local addresses (`169.254.0.0/16`).

## 2. How Reverse-DNS Leakage Happens

1. An internal host attempts to resolve a private address such as `10.1.30.20` by constructing a `PTR` query for `20.30.1.10.IN-ADDR.ARPA`.
2. If the site's recursive DNS resolvers are not configured to answer authoritatively for private reverse zones, they follow public `IN-ADDR.ARPA` delegations up to the public DNS root and `IN-ADDR.ARPA` servers.
3. To shield the root and `IN-ADDR.ARPA` infrastructure from high-volume unanswerable private-space queries, IANA delegates those reverse zones to the globally distributed **AS112** anycast cluster (documented in RFC 6304, later RFC 7534).
4. The nearest AS112 node replies with `NXDOMAIN` from source port 53 -- which firewalls logging unsolicited-looking responses or asymmetric NAT paths may flag as an attack.

## 3. Recommended Corrective Measures (RFC 6305 Section 7)

RFC 6305 advises operators **not** to simply block AS112 traffic at the perimeter (blocking causes repeated resolver retries, timeouts, and perceived network outages). Instead, sites should:

1. **Configure local authoritative empty zones**: Configure all site recursive resolvers to serve authoritative empty/local zones for RFC 1918 and link-local `IN-ADDR.ARPA` zones per **RFC 6303** (_Locally Served DNS Zones_).
2. **Audit internal hosts and stub resolvers**: Identify misconfigured hosts or appliances sending direct `PTR` queries outside the site's recursive resolvers.
3. **Optional private AS112 node**: Large networks may deploy an internal AS112 instance to absorb residual leaked queries locally.

## 4. Security & Privacy Considerations (RFC 6305 Section 10)

Leaking reverse-DNS queries to public AS112 nodes exposes internal private IP numbering plans, active subnet allocations, and host query cadence to external observers on the public Internet. Serving private reverse zones locally eliminates both external metadata leakage and wasted resolver RTTs.

## 5. References

- Abley, J., & Maton, W. (2011). _I'm Being Attacked by PRISONER.IANA.ORG!_ (RFC 6305). IETF. https://www.rfc-editor.org/info/rfc6305/
- DOI: https://doi.org/10.17487/RFC6305

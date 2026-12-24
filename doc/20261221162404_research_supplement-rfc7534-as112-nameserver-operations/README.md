# Research Supplement: RFC 7534 -- AS112 Nameserver Operations

- **Batch**: `21513-b498` (`code-producer-seat`, Track E `E661-E663`)
- **Primary Source**: J. Abley, W. Sotomayor, _AS112 Nameserver Operations_, IETF RFC 7534, Informational, May 2015, obsoletes RFC 6304 ([RFC Editor](https://www.rfc-editor.org/info/rfc7534/)).
- **Related Standards**: RFC 6303 (Locally Served DNS Zones), RFC 6305 (I'm Being Attacked by PRISONER.IANA.ORG!), RFC 7535 (AS112 Redirection Using DNAME), RFC 5001 (DNS Name Server Identifier / NSID), RFC 4786 (Operation of Anycast Services).

## 1. Purpose of the AS112 Project

Networks using non-globally-unique addresses (RFC 1918 private IPv4 space `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, link-local `169.254.0.0/16`, and related locally served zones) routinely leak reverse DNS (`IN-ADDR.ARPA`) queries onto the public Internet when local recursive resolvers are not configured with RFC 6303 locally served zones.

To absorb this misdirected query load and protect the root and `IN-ADDR.ARPA` infrastructure, the **AS112 project** operates a globally distributed, volunteer-run **anycast DNS sink** (RFC 4786) originating from Autonomous System Number **112**. RFC 7534 obsoletes RFC 6304 and documents how operators deploy and run an AS112 node.

## 2. Service Architecture: Direct Delegation vs. DNAME Redirection

RFC 7534 defines two complementary service models hosted on AS112 nodes:

### 2.1 Direct Delegation (Section 2.1.1)

Zones delegated directly to `prisoner.iana.org` / `blackhole-1.iana.org` / `blackhole-2.iana.org` are manually configured as authoritative empty zones (`db.dd-empty`) on every AS112 node:

- SOA MNAME: `prisoner.iana.org.`
- SOA RNAME: `hostmaster.root-servers.org.`
- Anycast prefixes: IPv4 `192.175.48.0/24` and IPv6 `2620:4f:8000::/48`.
- Limitation: Adding a new sinked zone requires every volunteer AS112 operator to update their local authoritative DNS configuration.

### 2.2 DNAME Redirection (Section 2.1.2 & RFC 7535)

To avoid requiring manual operator reconfigurations whenever IANA adds new sinked namespaces, RFC 7534 (paired with RFC 7535) introduces the `empty.as112.arpa` redirection target (`db.dr-empty`):

- SOA MNAME: `blackhole.as112.arpa.`
- SOA RNAME: `noc.dns.icann.org.`
- Anycast prefixes: IPv4 `192.31.196.0/24` and IPv6 `2001:4:112::/48`.
- New namespaces can be redirected via `DNAME` at the parent zone to `empty.as112.arpa.` without touching individual AS112 nodes.

## 3. Node Deployment and Routing Requirements (Section 3)

- **BGP origination**: Each node uses local ASN `112` and originates `192.175.48.0/24` and `192.31.196.0/24` (IPv4) and/or `2620:4f:8000::/48` and `2001:4:112::/48` (IPv6). Single-stack nodes simply omit advertisements for the unsupported address family.
- **No-transit policy**: Nodes must configure strict route-maps/prefix-lists so they only advertise the AS112 anycast prefixes and never act as a transit path between adjacent ASes.
- **Authoritative-only DNS**: Nodes must disable recursion, return authoritative `NXDOMAIN` responses with consistent negative-caching TTLs (1 week in the example zone files), and answer accurately so misconfigured resolvers cache negative results rather than retrying continuously.

## 4. Node Identification and Operational Diagnostics (Section 3.5 & Section 5)

Because AS112 is an anycast cloud, troubleshooting requires identifying which physical node answered a query. RFC 7534 recommends:

- Publishing node metadata in the `HOSTNAME.AS112.NET` and `HOSTNAME.AS112.ARPA` zones (`TXT` records identifying operator/location and optional `LOC` records per RFC 1876).
- Enabling **NSID** (RFC 5001) on DNS software implementations that support it so `dig +nsid` immediately identifies the responding node.
- Directing site administrators who report "attacks" from `prisoner.iana.org` to RFC 6305 and RFC 6303 so they fix local recursive resolver configuration rather than blocking AS112.

## 5. References

1. J. Abley, W. Sotomayor, _RFC 7534: AS112 Nameserver Operations_, May 2015: https://www.rfc-editor.org/info/rfc7534/
2. J. Abley, B. Dickson, W. Kumari, G. Michaelson, _RFC 7535: AS112 Redirection Using DNAME_, May 2015: https://www.rfc-editor.org/info/rfc7535/
3. M. Andrews, _RFC 6303: Locally Served DNS Zones_, July 2011: https://www.rfc-editor.org/info/rfc6303/
4. J. Abley, W. Sotomayor, _RFC 6305: I'm Being Attacked by PRISONER.IANA.ORG!_, July 2011: https://www.rfc-editor.org/info/rfc6305/

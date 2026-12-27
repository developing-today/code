# RFC 9726 (BCP 241) -- Operational Considerations for Use of DNS in IoT Devices

- **RFC**: 9726 (BCP 241)
- **Title**: Operational Considerations for Use of DNS in Internet of Things (IoT) Devices
- **Authors**: M. Richardson (Sandelman Software Works), W. Pan (Huawei)
- **Published**: March 2025
- **Category**: Best Current Practice (BCP 241)
- **Working Group / Area**: IETF OPSAWG / Operations and Management Area (OPS)
- **DOI**: https://doi.org/10.17487/RFC9726
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9726/
- **Related Specifications**: RFC 8520 (MUD), RFC 1794 (DNS Load Balancing), RFC 6066 (TLS SNI), RFC 6146/6147 (NAT64/DNS64), RFC 6762 (mDNS), RFC 7871 (EDNS Client Subnet), RFC 8106 (IPv6 RA DNS), RFC 8882 (DNS-SD), RFC 9019 (SUIT), RFC 9462 (DDR), RFC 9463 (DNR)

## 1. Purpose and Scope

RFC 9726 (BCP 241) provides operational best current practices for how IoT device manufacturers and network operators use DNS so that Manufacturer Usage Description (MUD, RFC 8520) controllers can reliably translate DNS-name-based Access Control Lists (ACLs) into Layer-3 firewall rules. It documents common DNS anti-patterns that break MUD enforcement and defines concrete practices for resilient, privacy-preserving IoT DNS resolution.

## 2. How MUD Controllers Map DNS Names to Firewall Rules

- A MUD file declares authorized peers by DNS domain name rather than hard-coded IP addresses.
- The MUD controller (either co-located with a Customer Premises Equipment (CPE) shared caching recursive resolver or operating remotely in an SDN controller) resolves those DNS names via forward lookups (A/AAAA) and installs corresponding L3 IP allow-list rules on the enforcement firewall.
- **Desynchronization Risks**: If the IoT device and the MUD controller receive different IP sets -- due to non-deterministic round-robin DNS (RFC 1794), geo-DNS / CDN steering, truncated DNS responses, or TTL skew -- the firewall blocks legitimate traffic or triggers false-positive security alerts.

## 3. Section 4 -- Anti-Patterns That Break MUD Enforcement

1. **Section 4.1 -- IP Address Literals in Firmware or Protocols**:
   - Hard-coding IPv4/IPv6 literals breaks NAT64/DNS64 (RFC 6146 / RFC 6147), disables TLS Server Name Indication (SNI, RFC 6066) and virtual multi-tenancy, and forces MUD file updates whenever cloud/CDN endpoints renumber.
2. **Section 4.2 -- Non-Deterministic Third-Party CDN / Cloud DNS Names**:
   - Pointing devices directly at generic third-party CDN or cloud names whose A/AAAA answers vary per query causes MUD controller and device caches to diverge.
   - *Mitigation*: Use a manufacturer-controlled CNAME or publish the complete, bounded set of authoritative server IPs.
3. **Section 4.3 -- Overly Generic Shared URLs**:
   - Hosting unrelated services or multiple vendors under a single shared bucket/host domain (differentiated only by HTTPS URL path) defeats MUD, because L3/L4 MUD firewalls cannot inspect or filter encrypted HTTPS paths.
4. **Appendix A -- Why Real-Time Reverse DNS (`PTR`) Fails**:
   - Attempting to authorize connections dynamically via `in-addr.arpa` / `ip6.arpa` PTR lookups introduces unacceptable packet-path latency, leaks device activity to external DNS operators, returns incomplete/stale results under virtual hosting, and fails entirely for wildcard DNS zones.

## 4. Section 6 -- Best Current Practice (BCP 241) Recommendations

- **6.1 Consistently Use DNS**: IoT devices MUST use DNS names rather than IP literals for all network endpoints (telemetry, control, firmware updates, time).
- **6.2 Primary Names in Manufacturer-Controlled Zones**: Assign distinct DNS names within a manufacturer-controlled zone for each logical function (e.g., separate FQDNs for telemetry vs. firmware updates) so MUD ACLs can scope access per function.
- **6.3 Stable CDN DNS Names and Complete Permuted Sets**: When using CDNs, select configurations with stable DNS names and non-minimal TTLs that return the complete (possibly permuted) set of A/AAAA records rather than rotating partial subsets.
- **6.4 Avoid Tailored / ECS Responses for MUD Names**: Disable EDNS Client Subnet (ECS, RFC 7871) or query-source-tailored DNS responses for names referenced in MUD files so that a remote MUD controller and a local IoT device resolve identical IP sets.
- **6.5 Prefer Local Network-Provided DNS Resolvers**: Devices SHOULD use local recursive resolvers learned via DHCP or IPv6 Router Advertisements (RFC 8106) and discover encrypted local DNS via ADD mechanisms (DDR RFC 9462, DNR RFC 9463), rather than hard-coding public Do53/DoT/DoH/DoQ resolvers. If a non-local fallback resolver is unavoidable, the MUD file MUST explicitly permit that resolver's IP addresses and ports (`53`, `853`, `443`).

## 5. Local Discovery, Privacy, and Security Considerations

- **mDNS / DNS-SD**: Local link discovery using mDNS (RFC 6762) and DNS-SD (RFC 8882) operates on link-local multicast and should be accounted for separately from WAN MUD DNS rules.
- **Privacy**: Prefer encrypted DNS (DoT/DoH/DoQ) to the local recursive resolver. Anonymize firmware-update checks so DNS queries do not leak device model/version or patch cadence (e.g., via DNSSEC-signed TXT records or RFC 9019 SUIT manifests).
- **Security**: Inaccurate or brittle MUD files cause excessive false-positive blocks and "Boy Who Cried Wolf" alert fatigue, leading operators to disable MUD enforcement entirely.
- **IANA Actions**: None.

## 6. Operational Compliance Checklist

1. Replace all hard-coded IP literals in device firmware with manufacturer-owned FQDNs.
2. Assign one dedicated FQDN per logical device function to avoid shared-host over-permissioning.
3. Configure authoritative DNS for MUD-referenced names with stable A/AAAA sets, non-minimal TTLs, and no ECS-based answer splitting.
4. Resolve DNS through DHCP/RA/DDR/DNR-discovered local resolvers; if external fallback resolvers exist, enumerate their exact IPs and ports (`53`, `853`, `443`) in the MUD profile.
5. Never rely on runtime PTR reverse-DNS lookups in firewall enforcement paths.

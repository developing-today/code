# Track F Research Supplement (F901-F903): Operational Considerations for Use of DNS in IoT Devices (RFC 9726 / BCP 241)

- **Batch**: `21513-b682` (`offset-producer-seat`)
- **Track / Items**: Track F (`F901`, `F902`, `F903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9726 (BCP 241) - Operational Considerations for Use of DNS in Internet of Things (IoT) Devices](https://www.rfc-editor.org/info/rfc9726/) (March 2025, Best Current Practice, OPSAWG / OPS Area, Authors: M. Richardson, W. Pan, DOI: https://doi.org/10.17487/RFC9726)

## 1. F901: MUD Controller Name-to-IP Mapping and DNS Anti-Patterns

Manufacturer Usage Descriptions (MUD, RFC 8520) express device Access Control Lists (ACLs) using DNS names, yet the policy enforcement point (typically a firewall) sees only Layer 3 IP addresses and Layer 4 ports. RFC 9726 models how MUD controllers perform forward DNS lookups and refresh mappings by TTL, highlighting why shared recursive resolvers (such as residential CPE co-hosting firewall, MUD controller, and caching resolver) avoid split-view ACL drift.

### Anti-Patterns That Break MUD Enforcement (Section 4 & Appendix A)

- **IP Address Literals**: Hardcoding or returning IP literals in firmware-update protocols breaks dual-stack / NAT64+DNS64 (RFC 6146 / RFC 6147) reachability, complicates TLS certificate validation and multi-tenant SNI (RFC 6066), and forces constant MUD file churn.
- **Non-Deterministic Third-Party CDN Names**: Returning unpredictable cloud storage or CDN hostnames outside manufacturer control prevents pre-populating MUD ACLs.
- **Overly Generic Shared Hostnames**: Using a single shared hostname (e.g., `s3.example.com`) allows a compromised IoT device to reach unrelated customer buckets because MUD filters endpoints/ports, not HTTPS URL paths.
- **Real-Time Reverse DNS (PTR) Lookups (Appendix A)**: Attempting on-the-fly `in-addr.arpa` / `ip6.arpa` lookups fails due to cold-cache latency (2-3 NS round trips), passive activity-pattern leakage, stale/incomplete PTR mappings behind virtual hosting, and incompatibility with wildcard forward DNS domains.

## 2. F902: Best Current Practices for IoT Manufacturers (Section 6)

RFC 9726 establishes five core BCP recommendations for MUD-compatible IoT DNS usage:

| Practice                                  | Operational Requirement                                                                                                                                                                                                                                                          |
| :---------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Consistently Use DNS**                  | Avoid IP literals in all device and firmware-update protocols; use DNS names throughout.                                                                                                                                                                                         |
| **Manufacturer-Controlled Primary Names** | Allocate distinct DNS names per logical function inside manufacturer-owned zones, using CNAME aliases to production/CDN backends.                                                                                                                                                |
| **Stable CDN DNS Names**                  | Prefer CDNs with reasonable TTLs and complete, permuted A/AAAA RRsets rather than ultra-low-TTL partial subsets.                                                                                                                                                                 |
| **Avoid Tailored DNS Responses**          | Do not rely on `edns-client-subnet` (RFC 7871) or geolocation-tailored partial replies that diverge between the device and MUD controller.                                                                                                                                       |
| **Prefer DHCP / RA-Learned Resolvers**    | Use locally provisioned resolvers via DHCP, IPv6 RA (RFC 8106), or ADD discovery (RFC 9462 / RFC 9463). Fall back to public resolvers only on repeated total failure, and explicitly declare any fallback resolver IPs and ports (53, 853 for DoT, 443 for DoH) in the MUD file. |

## 3. F903: mDNS/DNS-SD Interactions, Privacy, and Security Trade-Offs

- **Local Discovery Boundaries (Section 7)**: Malware on the local link can inject external A/AAAA records into mDNS (RFC 6762) replies; MUD protects devices by blocking unlisted external targets. Enterprise multi-subnet DNS-SD (RFC 8882) can traverse intra-department MUD firewalls unless explicitly accounted for.
- **DNS Privacy & Update Anonymization (Sections 5 & 9)**: Outsourcing DNS to public resolvers breaks MUD view alignment and exposes device inventory to third parties. The preferred architecture is encrypted DNS (DoT/DoH/DoQ) to a **local** recursive resolver. Manufacturers should consider third-party shared update services or DNSSEC-signed TXT version records (and RFC 9019 firmware architecture) to reduce passive device-type fingerprinting.
- **Alert Fatigue Prevention (Section 10)**: Inaccurate MUD files trigger spurious firewall exceptions ("Boy Who Cried Wolf"), causing operators to disable MUD enforcement entirely. Slightly more permissive but accurate MUD files are preferable to brittle policies that generate false alerts. RFC 9726 has no IANA actions.

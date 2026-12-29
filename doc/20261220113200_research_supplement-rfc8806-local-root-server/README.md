# Research Supplement: RFC 8806 -- Running a Root Server Local to a Resolver

- **Batch / Track / Cells**: `21513-b440` / Track E / `E583-E585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - W. Kumari and P. Hoffman, "Running a Root Server Local to a Resolver", RFC 8806, Informational (obsoletes RFC 7706), June 2020 (`https://www.rfc-editor.org/info/rfc8806/`, DOI `https://doi.org/10.17487/RFC8806`)
  - Related specifications: RFC 4033 (DNSSEC), RFC 8976 (ZONEMD Zone Message Digest).

## 1. Motivation: Latency, Resilience, and Query Privacy

Recursive DNS resolvers may experience high round-trip times to public root servers, degraded availability during network attacks, or third-party observation of root-level queries. RFC 8806 describes running a complete copy of the DNS root zone (`.`) locally on the same host as the recursive resolver -- either on a loopback address (`127/8` or `::1`) or embedded within the resolver software itself -- cutting root lookup latency and keeping root queries off the external wire.

## 2. Mandatory Requirements and Isolation Boundaries

1. **Mandatory DNSSEC Validation**: The recursive resolver **MUST** validate signed records with DNSSEC (RFC 4033) and maintain an up-to-date root Key Signing Key (KSK) trust anchor so tampered zone data is rejected.
2. **Host-Local Access Only**: The local authoritative root service **MUST** answer queries only from the recursive resolver on the same host (never exposed to external clients). This confines any blast radius from a stale or altered local root copy to that single resolver.
3. **Preserve Unsigned Glue**: Operators **SHOULD NOT** modify unsigned glue records in the local root zone copy, as altered glue can break referral resolution.

## 3. Zone Acquisition and Operational Trade-Offs

- **Acquisition**: The local root zone is typically transferred via AXFR from root-zone transfer sources (e.g., ICANN/root operators or services like LocalRoot with DNS NOTIFY) or fetched over HTTPS/zone files and verified with DNSSEC / ZONEMD (RFC 8976).
- **Modern Resolver Integration**: BIND (`mirror` zones), Unbound (`auth-zone`), and Knot Resolver (`prefill`) provide built-in mechanisms that also fall back to public root servers if local root refresh fails.
- **Operational Fragility**: Co-locating the root zone introduces fate-sharing and refresh-monitoring duties; if AXFR/refresh stalls past SOA expiry without fallback, resolution fails.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.

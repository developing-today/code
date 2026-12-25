# Research Supplement: RFC 9077 -- NSEC and NSEC3 TTLs and Aggressive Use (E505-E507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b381` / `E505-E507` (Track E)
- **Primary Sources**:
  - P. van Dijk, _NSEC and NSEC3: TTLs and Aggressive Use_, RFC 9077 (Proposed Standard, July 2021; Updates RFCs 4034, 4035, 5155, and 8198): https://www.rfc-editor.org/info/rfc9077/
  - IETF Datatracker (`draft-ietf-dnsop-nsec-ttl-05`): https://datatracker.ietf.org/doc/draft-ietf-dnsop-nsec-ttl/05/

## 1. The Negative-Caching TTL Mismatch

Under RFC 2308, a DNS resolver sets the negative-cache TTL to the **minimum** of the returned SOA record's own TTL and its `MINIMUM` field. However, RFCs 4034, 4035, and 5155 originally stated that NSEC and NSEC3 records "SHOULD have the same TTL value as the SOA minimum TTL field."

When a zone configured a short SOA TTL (for example, `900` seconds) alongside a large `SOA.MINIMUM` (for example, `86400` seconds), ordinary negative responses expired after 15 minutes, whereas NSEC/NSEC3 records carried an 86400-second TTL. Once RFC 8198 introduced **Aggressive Use of DNSSEC-Validated Cache** (synthesizing `NXDOMAIN` and `NODATA` directly from cached NSEC/NSEC3 records), resolvers could keep synthesizing negative answers for a full day instead of the operator's intended 15 minutes.

## 2. Normative Updates (`MUST` Alignment with RFC 2308)

RFC 9077 updates RFCs 4034, 4035, 5155, and 8198 and upgrades the requirement level from `SHOULD` to `MUST`:

- **NSEC and NSEC3 TTL Rule**: The TTL of every returned NSEC or NSEC3 RR **MUST** be the lesser of the zone SOA record's `MINIMUM` field and the TTL of the SOA record itself (`min(SOA.MINIMUM, SOA.TTL)`).
- **Incremental Signing Caveat**: Because some DNSSEC signers update NSEC/NSEC3 chains incrementally, a transient inconsistency between the observed and expected TTL MAY exist during updates.
- **Security Impact**: Aligning NSEC/NSEC3 TTLs with `min(SOA.MINIMUM, SOA.TTL)` limits cache-seeding attacks in which an attacker queries nonexistent names before a new record is published to pin aggressive negative responses in resolver caches longer than intended.

## 3. Architecture and Verification Notes

- DNSSEC signer and authoritative server conformance tests should verify that changing either `SOA.TTL` or `SOA.MINIMUM` clamps emitted NSEC/NSEC3 TTLs to `min(SOA.MINIMUM, SOA.TTL)`.
- Operators lowering `SOA.TTL` should also check whether their signer reuses `SOA.TTL` or `SOA.MINIMUM` as a default for `DNSKEY` or wildcard expansion lifetimes.
  - P. van Dijk, *NSEC and NSEC3: TTLs and Aggressive Use*, RFC 9077 (Proposed Standard, July 2021; Updates RFCs 4034, 4035, 5155, and 8198): https://www.rfc-editor.org/info/rfc9077/

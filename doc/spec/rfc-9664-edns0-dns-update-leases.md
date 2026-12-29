# RFC 9664: An EDNS(0) Option to Negotiate Leases on DNS Updates

## Document Metadata

| Field                | Value                                                                       |
| -------------------- | --------------------------------------------------------------------------- |
| RFC Number           | RFC 9664                                                                    |
| Title                | An EDNS(0) Option to Negotiate Leases on DNS Updates                        |
| Category             | Standards Track (Proposed Standard)                                         |
| Published            | June 2025                                                                   |
| Authors              | S. Cheshire, T. Lemon (Apple Inc.)                                          |
| Working Group / Area | Extensions for Scalable DNS Service Discovery (DNSSD) / Internet Area (INT) |
| Stream               | IETF                                                                        |
| DOI                  | 10.17487/RFC9664                                                            |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9664/                                    |

## 1. Overview and Scope

RFC 9664 specifies the `Update Lease` EDNS(0) option (Option Code `2`) for DNS Dynamic Updates (RFC 2136). Mobile or intermittently connected hosts frequently add Resource Records (RRs) via DNS Update and later disconnect without deleting them. By negotiating an explicit lease lifetime between the DNS Update Requester and the authoritative DNS server, the server can automatically garbage-collect stale RRs that are not refreshed before expiration.

This mechanism is a core building block of the DNS-SD Service Registration Protocol (SRP, RFC 9665).

## 2. Wire Format (Section 4)

Carried inside the EDNS(0) `OPT` pseudo-RR (RFC 6891) of a DNS Update Request or Response:

| Field           | Type        | Description                                                                       |
| --------------- | ----------- | --------------------------------------------------------------------------------- |
| `OPTION-CODE`   | `u_int16_t` | `UPDATE-LEASE` (`2`)                                                              |
| `OPTION-LENGTH` | `u_int16_t` | `4` (`LEASE` only) or `8` (`LEASE` + `KEY-LEASE`)                                 |
| `LEASE`         | `u_int32_t` | Big-endian lease duration in seconds (desired in Request; granted in Response)    |
| `KEY-LEASE`     | `u_int32_t` | Optional big-endian lease duration in seconds for `KEY` RRs (8-byte variant only) |

- **4-byte variant**: `LEASE` governs all RRs in the Update section (including `KEY` RRs).
- **8-byte variant**: `LEASE` governs non-`KEY` RRs, while `KEY-LEASE` governs `KEY` RRs (allowing SRP clients to reserve names longer than active service records).
- **Backward compatibility (Section 4.3)**:
  - Server receiving 8-byte variant MUST reply with 8-byte variant.
  - Server receiving 4-byte variant MUST apply `LEASE` to both regular and `KEY` RRs and reply with 4-byte variant.
  - Requester sending 8-byte variant that receives a 4-byte reply MUST treat the returned `LEASE` as applying to both regular and `KEY` RRs.

## 3. Registration and Startup Jitter (Sections 4.1-4.3)

- **Default lease request**: Requesters MUST include `Update Lease` on non-permanent updates and SHOULD request at least `1800` seconds (30 minutes), unless faster churn is expected.
- **Startup random delay**: Before sending an initial `Registration Request` on startup, the Requester MUST delay transmission by a random interval in **`0-3000` milliseconds** with granularity `<= 10` ms to avoid synchronized thundering herds after power recovery.
- **Authoritative lease authority**: On any successful DNS Update (`RCODE = 0`) carrying `Update Lease`, the server MUST include `Update Lease` in the response with the granted duration (which may be shorter, equal, or longer). Requesters MUST use the server-granted duration to schedule refreshes; if the server omits `Update Lease`, the Requester SHOULD still refresh using its requested duration.

## 4. Refresh Requests and Coalescing (Section 5)

- **Refresh timing**: After a successful Registration or Refresh, the Requester MUST schedule the next `Refresh Request` at **`80%` of the granted lease duration plus a random offset of `0%-5%`** (`80%-85%` of lease lifetime).
- **Idempotent prerequisites**: Refresh Requests SHOULD NOT include prerequisites that fail either when the previous registration is still active or when it was lost (e.g., server reboot), so a Refresh can seamlessly re-register lost state.
- **Retry window**: If a Refresh gets no answer, retry across the remaining `15%-20%` of the lease (for example, 9 evenly spaced retries until expiry), then fall back to standard UDP/TCP retransmission (Section 6; RFC 1035, RFC 1536, RFC 8085).
- **Coalescing (Section 5.2.1)**: A Requester MAY coalesce multiple Registrations to the same server into a single Refresh once at least one RR has elapsed `>= 75%` of its lease, provided UDP truncation does not occur (otherwise split or use TCP). Requesters SHOULD NOT refresh when all RRs have `> 50%` lease remaining (except sleepy/power-constrained devices or one-shot lease renegotiation).
- **SOA serial stability (Section 5.3)**: A server MUST NOT increment the zone's `SOA` serial on a Refresh that does not change zone contents, and MUST increment the serial if the Refresh does alter zone contents.

## 5. Garbage Collection and Security Bounds (Sections 7-8)

- **Expiration**: Once a lease elapses without refresh, the server MUST NOT return the expired RR in answers and MAY delete it from storage.
- **Recommended server bounds**:
  - **Minimum lease**: Server MUST enforce a default minimum (`30` seconds RECOMMENDED for both `LEASE` and `KEY-LEASE`, with longer operational defaults such as 1 hour) to prevent refresh storms.
  - **Maximum lease**: Server should enforce a default upper bound (`24` hours RECOMMENDED for `LEASE`, `7` days RECOMMENDED for `KEY-LEASE`) so abandoned records are eventually reclaimed.
- **Authentication & DoS**: Authenticate updates via `TSIG` (RFC 8945), `SIG(0)` (RFC 2931), or SRP First-Come-First-Served Naming (RFC 9665), with least-privilege keys and UDP/TCP flood protection (RFC 4953).

## 6. IANA Considerations (Section 9)

Updated `DNS EDNS0 Option Codes (OPT)` registry: Value `2`, Name `Update Lease`, Status `Standard`, Reference `RFC 9664`.

# Research Supplement: RFC 9664 -- An EDNS(0) Option to Negotiate Leases on DNS Updates

- **Batch**: `21513-b435` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E577-E579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc9664/ (S. Cheshire, T. Lemon; IETF Proposed Standard, DNSSD WG, June 2025)

## 1. Purpose and Scope

Standard DNS Dynamic Update (RFC 2136) allows hosts to add Resource Records (RRs) to an authoritative DNS server, but provides no built-in expiration mechanism when a mobile or ephemeral device disconnects without deleting its records. RFC 9664 standardizes the **Update Lease EDNS(0) option** (IANA `DNS EDNS0 Option Codes (OPT)` value `2`), enabling DNS Update Requesters and authoritative servers to negotiate a bounded lease lifetime so stale RRs are automatically garbage-collected if not refreshed.

## 2. Wire Variants and Lease Semantics

The Update Lease option is carried inside the EDNS(0) `OPT` pseudo-RR (RFC 6891) of a DNS Update Request and its corresponding Lease Update Response:

- **4-Byte Variant (`LEASE`)**: Specifies a single 32-bit lease duration (in seconds) applying to all RRs in the Update section.
- **8-Byte Variant (`LEASE` + `KEY-LEASE`)**: Specifies `LEASE` for ordinary RRs and a separate `KEY-LEASE` duration for any `KEY` RRs in the Update section (allowing cryptographic host identity keys to outlive shorter-lived service/address registrations and prevent name hijacking while a device sleeps).
- **Authoritative Negotiation**: Requesters MUST use the lease durations returned by the server in the Lease Update Response (rather than the requested values) when scheduling subsequent Refresh Requests.
- **Recommended Floor**: RFC 9664 recommends a minimum of 30 seconds for both `LEASE` and `KEY-LEASE`, while advising much longer durations (e.g., 1 hour) in typical deployments to bound renewal traffic.

## 3. Operational Context

- **DNS-SD & SRP**: Update Lease is a core building block for DNS-based Service Discovery (RFC 6763) and Service Registration Protocol (SRP) on Thread/Matter and managed enterprise networks, ensuring departed devices do not leave orphaned `SRV`/`TXT`/`AAAA` records behind.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 9664 URL resolves and verify EDNS0 option code `2` and 4-byte/8-byte `LEASE`/`KEY-LEASE` behavior against RFC 9664.

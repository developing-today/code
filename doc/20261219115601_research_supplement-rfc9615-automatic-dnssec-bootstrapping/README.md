# Research Supplement: RFC 9615 Automatic DNSSEC Bootstrapping

- **Batch**: `21513-b393` (Track E, cells `E520-E522`)
- **Primary Source**: P. Thomassen and N. Wisiol, "Automatic DNSSEC Bootstrapping Using Authenticated Signals from the Zone's Operator," RFC 9615, July 2024 (<https://www.rfc-editor.org/info/rfc9615/>)

## 1. Problem Statement and Updates

Prior to RFC 9615, CDS/CDNSKEY maintenance (RFC 7344 and RFC 8078) could securely update DS records only once a DNSSEC chain of trust already existed; initial DS provisioning for an unsigned delegation had no DNSSEC-authenticated channel. RFC 9615 updates RFC 7344 and RFC 8078 by allowing a child DNS operator to publish DNSSEC-authenticated bootstrapping signals under its own signed nameserver domains.

## 2. Signaling Domains and Copublication Rules

- **Chain of Trust (Section 3.1)**: Each signaling domain `_signal.<ns>` (for out-of-bailiwick NS hostnames of the child zone) MUST reside in a DNSSEC-signed zone with a valid publicly resolvable chain of trust.
- **Signaling Name Construction (Section 3.2 & 4.1)**: For a child zone `example.co.uk` served by `ns1.example.net` and `ns2.example.org`, the operator copublishes the child's apex `CDS`/`CDNSKEY` RRsets at:
  - `_dsboot.example.co.uk._signal.ns1.example.net`
  - `_dsboot.example.co.uk._signal.ns2.example.org`
- **Authentication & Consistency**:
  - Each signaling RRset MUST be signed with the signaling zone's key(s) (`RRSIG`) and match the child apex `CDS`/`CDNSKEY` RRset identically.
  - Signaling domains falling inside the child zone itself (in-domain NS) are not used for bootstrapping validation.
  - There MUST NOT be a zone cut at a signaling name.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9615 URL resolves.

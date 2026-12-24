# Research Supplement: IETF RFC 7344 -- Automating DNSSEC Delegation Trust Maintenance (CDS/CDNSKEY)

- **Batch / Track**: `21513-b460` / Track E (`E610-E612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - W. Kumari et al., "Automating DNSSEC Delegation Trust Maintenance", IETF RFC 7344 (Informational, September 2014; updated by RFC 8078, RFC 9615, RFC 9975): https://www.rfc-editor.org/info/rfc7344/

## 1. Resource Record Definitions

RFC 7344 introduces two DNS resource record types allowing a signed Child zone to signal its desired Delegation Signer (`DS`) RRset to its Parent zone:

- **`CDS` (Child DS)**: Carries the same wire and presentation format as a standard `DS` record; treated as an ordinary RR type by authoritative servers and resolvers.
- **`CDNSKEY` (Child DNSKEY)**: Allocated RR type code `60` by IANA; carries the same wire and presentation format as a `DNSKEY` record.

Use of `CDS`/`CDNSKEY` is optional. If a Child publishes either record type, it SHOULD publish both, and if both are present their represented key sets MUST match in content.

## 2. Child Publication and Continuity Rules

- **Absence means no change**: If neither `CDS` nor `CDNSKEY` is present in the Child zone, the Parental Agent MUST take no action and MUST NOT delete or modify the existing `DS` RRset.
- **Continuity invariant**: Published `CDS`/`CDNSKEY` RRsets MUST satisfy validation rules (RFC 7344 Section 4.1) and MUST NOT break the current delegation if applied to the Parent's `DS` RRset. Invalid records MUST be ignored and SHOULD be logged.
- **Post-sync cleanup**: Once the Parent's `DS` RRset matches the published `CDS`/`CDNSKEY` RRset (verifiable by querying the Parent for `DS`), the Child DNS operator MAY delete the `CDS`/`CDNSKEY` RRset.

## 3. Parental Agent Consumption

- **Discovery**: Parental Agents (registries or registrars acting on behalf of the registrant) typically detect updates by periodically polling Child zones that already have a `DS` record.
- **Comparison and update**: If the Parental Agent consumes `CDNSKEY`, it computes the corresponding `DS` digest(s) before comparing against the existing Parent `DS` RRset; when valid differences exist, it updates the Parent `DS` RRset accordingly.
- **Follow-on specifications**: Subsequent standards (RFC 8078, RFC 9615, RFC 9975) extend RFC 7344 with parent-side management policies, authenticated bootstrapping, and `CDS`/`CDNSKEY`/`CSYNC` consistency clarifications.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No DNS client/server code or configuration files are modified.

# Research Supplement: IETF RFC 8749 -- Moving DNSSEC Lookaside Validation (DLV) to Historic Status

- **Track / Slice**: Track E (`E637-E639`)
- **Batch**: `21513-b480` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: W. Mekking and D. Mahoney, _Moving DNSSEC Lookaside Validation (DLV) to Historic Status_, IETF RFC 8749, Standards Track, March 2020, `https://www.rfc-editor.org/info/rfc8749/` (updates RFC 6698 and RFC 6840 `https://www.rfc-editor.org/info/rfc6840/`)

## 1. Context and Retirement Scope

DNSSEC Lookaside Validation (DLV) was created as a transitional mechanism allowing zones to publish DNSSEC trust anchors outside the standard DNS root-to-TLD delegation chain before the root zone and major TLDs were signed. With the DNS root signed and widespread TLD DNSSEC deployment, DLV became obsolete. RFC 8749 formally retires DLV by:

- **Reclassifying RFC 4431 and RFC 5074 as Historic**: Marks the `DLV` resource record definition (RFC 4431) and DLV operational protocol (RFC 5074) as Historic.
- **Updating RFC 6698 (DANE / TLSA)**: Excludes the `DLV` resource record from DANE certificate/trust-anchor validation references.
- **Updating RFC 6840 (DNSSEC Implementation Notes)**: Excludes DLV registries from DNSSEC validator trust-anchor selection.

## 2. Operational Rationale in Validators

RFC 8749 notes that although earlier guidance framed DLV alongside standard trust anchors, major validating resolvers (such as BIND 9 and Unbound) treated a DLV trust anchor solely as a fallback mechanism. Formally removing DLV from the trust-anchor selection path in RFC 6840 simplifies validator state machines and eliminates unnecessary external lookaside queries and third-party registry dependencies.

## 3. Specification-Generation Relevance

1. **Deprecation Hygiene Across Dependent Specs**: Retiring a transitional extension cleanly requires updating every downstream specification that references it (here both RFC 6698 for DANE and RFC 6840 for validator trust-anchor selection), not merely marking the original RFC Historic.
2. **Single Trust-Anchor Chain**: Modern DNSSEC validator specs should model trust-anchor validation strictly along the root-to-child DS/DNSKEY chain without lookaside fallback branches.

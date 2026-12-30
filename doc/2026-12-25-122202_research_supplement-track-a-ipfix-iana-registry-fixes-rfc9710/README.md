# Track A Research Supplement: IPFIX Entities IANA Registry Fixes (RFC 9710)

- **Batch**: `21513-b678`
- **Track & Items**: Track A (`A898-A900`)
- **Primary Source**: [RFC 9710: Simple Fixes to the IP Flow Information Export (IPFIX) Entities IANA Registry](https://www.rfc-editor.org/info/rfc9710/)
- **DOI**: `https://doi.org/10.17487/RFC9710`
- **Metadata**: February 2025, Proposed Standard, OPSAWG (OPS Area), Authors: M. Boucadair, B. Claise
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9710 standardizes and repairs entries across the IANA "IP Flow Information Export (IPFIX) Entities" registry (`https://www.iana.org/assignments/ipfix`), which serves as the normative reference for IPFIX Information Elements (IEs) per RFC 7012. Rather than duplicating subregistry tables or burying URLs inside prose `Description` fields, RFC 9710 enforces structured registry pointers in `Additional Information` so automated telemetry Collectors can reliably ingest registry updates (e.g., via scheduled jobs) without manual parser hacks.

## 2. Governance Rationale: Why an RFC Was Required (Section 3)

Although IPFIX IE-DOCTORS (RFC 7013) manage routine registry maintenance, Section 5.1 of RFC 7013 forbids experts from overruling IETF consensus for Information Elements originally registered via the IETF stream. Consequently, correcting longstanding type errors, broken references, and inconsistent subregistry citations in IETF-stream IEs required an IETF Standards Track document.

## 3. Four Categories of Registry Repairs (Sections 4-7)

1. **Description and Data-Type Corrections (Section 4)**:
   - `forwardingStatus` (Value 89): Corrected the registered Abstract Data Type from `unsigned8` back to `unsigned32` (matching RFC 7270) while clarifying that the current version uses IPFIX reduced-size encoding (RFC 7011 Section 6.2) exported as `unsigned8` in the least-significant byte (2-bit Status + 6-bit Reason code).
   - `sourceTransportPort`, `destinationTransportPort`, `collectorTransportPort`, `exporterTransportPort`: Fixed copy-paste errors (e.g., destination port pointing to UDP source port), added DCCP (RFC 4340) where applicable, and unified references to `https://www.iana.org/assignments/service-names-port-numbers`.
2. **Adding Missing IANA Registry Pointers (Section 5, Table 1)**:
   - Linked 8 IEs to their authoritative IANA registries under `Additional Information`: `icmpTypeCodeIPv4` (32), `igmpType` (33), `icmpTypeCodeIPv6` (139), `icmpTypeIPv4` (176), `icmpCodeIPv4` (177), `icmpTypeIPv6` (178), `icmpCodeIPv6` (179), and `privateEnterpriseNumber` (346).
3. **Consistent Subregistry Citations (Section 6)**:
   - Normalized 24 IEs (including `mplsTopLabelType`, `classificationEngineId`, `flowEndReason`, `natOriginatingAddressRealm`, `natEvent`, `firewallEvent`, `biflowDirection`, `observationPointType`, `anonymizationTechnique`, `natType`, `selectorAlgorithm`, `informationElementDataType`, `informationElementSemantics`, `informationElementUnits`, `portRangeStart`/`End`, `ingressInterfaceType`/`egressInterfaceType`, `valueDistributionMethod`, `flowSelectorAlgorithm`, `dataLinkFrameType`, `mibCaptureTimeSemantics`, `natQuotaExceededEvent`, and `natThresholdEvent`) by moving URLs out of `Description` into `Additional Information`, aligning renamed registries (`IPFIX Information Element Data Types`, `IPFIX Information Element Units`), and correcting swapped RFC 6144/6146 NAT46/NAT64 references.
4. **Orphaned Cross-Reference Cleanup (Section 7)**:
   - Repaired dangling `"as defined below"` / `"as specified above"` / unnamed section pointers in `collectionTimeMilliseconds`, `messageMD5Checksum`, `anonymizationFlags` (adding explicit RFC 6235 Sections 5.1 and 7.2.2 citations), `informationElementDescription` (citing RFC 5610 Section 4), `distinctCountOfDestinationIPAddress`, and `externalAddressRealm` (explicitly naming `internalAddressRealm`).

## 4. Engineering Relevance for `developing-today/code`

- **Machine-Readable Registry Hygiene (`A898`)**: Separating canonical references into structured metadata fields (never duplicating enum tables inside free-text descriptions) keeps automated schema/collector generators drift-free.
- **Reduced-Size Wire Encoding vs. Schema Type (`A899`)**: The `forwardingStatus` `unsigned32`-with-`unsigned8`-export distinction is a key pattern for forward-compatible bitfield telemetry schemas.
- **Living Documentation Integrity (`A900`)**: Mirrors our own living-doc drift audits by replacing relative prose pointers (`"below"`/`"above"`) with explicit, self-contained cross-references.

# Research Supplement: IETF RFC 9542 (BCP 141) - IANA Considerations and IETF Protocol and Documentation Usage for IEEE 802 Parameters

- **Primary Source**: D. Eastlake 3rd, J. Abley, and Y. Li, "IANA Considerations and IETF Protocol and Documentation Usage for IEEE 802 Parameters", IETF RFC 9542 (BCP 141), Best Current Practice, DOI 10.17487/RFC9542, April 2024 (<https://www.rfc-editor.org/info/rfc9542/>).
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Batch `21513-b651`, Track H `H859-H861`).

## Summary

RFC 9542 (BCP 141) obsoletes RFC 7042 and establishes Best Current Practice guidelines for how IETF protocols and specifications reference IEEE 802 parameters (such as Ethernet MAC addresses, EtherTypes, and Organizationally Unique Identifiers), how IANA assigns code points under the IANA OUI, and which reserved values should be used safely in technical documentation and examples.

## Key Governance and Allocation Principles

1. **IANA OUI Sub-Allocations**: Defines structured IANA assignment policies for unicast and multicast 48-bit (EUI-48) and 64-bit (EUI-64) MAC addresses and protocol identifiers allocated under the IANA Organizationally Unique Identifier (OUI).
2. **Documentation-Safe Values**: Reserves explicit IEEE 802 parameter values for examples, RFCs, and test fixtures so documentation never collides with production vendor hardware or live multicast groups.
3. **Cross-SDO Coordination**: Clarifies the boundary between IEEE Registration Authority (IEEE RA) global allocations and IANA-managed sub-registries used by IETF protocols.
4. **Standards Hygiene**: Replaces RFC 7042 to reflect updated IETF registration procedures and current IEEE 802 numbering practices.

## Architectural Relevance

For LAN discovery, local-network framing, and test fixture authoring in `developing-today/code`, RFC 9542 (BCP 141) provides the authoritative reference for choosing documentation-safe MAC/OUI fixtures in unit tests and avoiding accidental collisions with reserved Ethernet/IEEE 802 code points.

# Research Supplement: IETF RFC 9514 - Border Gateway Protocol - Link State (BGP-LS) Extensions for Segment Routing over IPv6 (SRv6)

- **Primary Source**: G. Dawra, C. Filsfils, K. Talaulikar, et al., "Border Gateway Protocol - Link State (BGP-LS) Extensions for Segment Routing over IPv6 (SRv6)", IETF RFC 9514, Proposed Standard, DOI 10.17487/RFC9514, December 2023 (<https://www.rfc-editor.org/info/rfc9514/>).
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Batch `21513-b651`, Track A `A862-A864`).

## Summary

RFC 9514 defines extensions to BGP - Link State (BGP-LS) to advertise Segment Routing over IPv6 (SRv6) Segment Identifiers (SIDs), endpoint behaviors, and topology attributes to external controllers and path computation elements. It mirrors the BGP-LS MPLS Segment Routing architecture (RFC 9085) for the SRv6 data plane.

## Protocol Encoding and Core TLVs

1. **Multi-Source Advertisement**: Supports exporting SRv6 SIDs and related attributes sourced from link-state IGPs (IS-IS per RFC 9352, OSPFv3 per RFC 9513), BGP Egress Peer Engineering (EPE), or locally instantiated Direct protocol SIDs.
2. **Mandatory SRv6 Endpoint Behavior TLV (Type 1250, Length 4)**: Included in the BGP-LS Attribute associated with the BGP-LS SRv6 SID NLRI, encoding:
   - `Endpoint Behavior` (2 octets): Code point from the IANA SRv6 Endpoint Behaviors registry (RFC 8986).
   - `Flags` (1 octet): Maps to IS-IS/OSPFv3 encodings when IGP-sourced; undefined flags MUST be set to 0 on origination and ignored on receipt.
   - `Algorithm` (1 octet): Must be 0 unless locally associated with an SRv6 Locator algorithm (e.g., Flexible Algorithm).
3. **Controller Visibility**: Decouples topology collection from individual IGP domains so centralized or federated path controllers can compute end-to-end SRv6 segment lists with explicit behavior semantics.

## Architectural Relevance

For topology registries, capability-typed routing descriptors, and structured TLV wire schemas in `developing-today/code`, RFC 9514 exemplifies clean forward-compatible binary framing: mandatory behavior code points backed by an explicit registry, zero-filled/ignored reserved flags, and uniform export across heterogeneous discovery sources.

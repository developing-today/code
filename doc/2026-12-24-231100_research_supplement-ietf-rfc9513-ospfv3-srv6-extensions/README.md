# RFC 9513: OSPFv3 Extensions for Segment Routing over IPv6 (SRv6)

## Primary Source

- **Standard**: IETF RFC 9513 (Proposed Standard, December 2023)
- **Authors**: Z. Li, Z. Hu, K. Talaulikar, P. Psenak
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9513/
- **Related Specifications**: RFC 8986 (SRv6 Network Programming), RFC 8754 (IPv6 Segment Routing Header), RFC 9259 (SRv6 Operations), RFC 9350 (IGP Flexible Algorithm)

## Scope and Purpose

RFC 9513 defines the OSPFv3 protocol extensions required to advertise Segment Routing over IPv6 (SRv6) capabilities, locators, and Segment Identifiers (SIDs) within an OSPFv3 routing domain. By extending OSPFv3 Link State Advertisements (LSAs) and TLVs, routers can distribute SRv6 topology and reachability information without requiring separate signaling protocols.

## Key Protocol Elements

### 1. SRv6 Locator LSA and SRv6 Locator TLV

- **SRv6 Locator LSA**: Carries SRv6 locator prefixes and associated SID advertisements across an OSPFv3 area or AS scope.
- **SRv6 Locator TLV (Type 20)**:
  - Encodes the locator prefix length, prefix bits, metric, algorithm, and route type.
  - Includes a 2-octet Reserved field that MUST be set to zero on transmission and MUST be ignored on receipt.
  - Supports associating locators with IGP Flexible Algorithms as defined in RFC 9350, allowing constraint-based path computation over SRv6.

### 2. SRv6 SID Sub-TLVs

RFC 9513 defines sub-TLVs for advertising 16-octet (128-bit) IPv6 SIDs and their endpoint behaviors:

- **SRv6 End SID Sub-TLV**: Advertises node-level Endpoint (End) SIDs associated with an SRv6 locator.
- **SRv6 End.X SID Sub-TLV**: Advertises adjacency-level Endpoint with Layer-3 cross-connect (End.X) SIDs on point-to-point links.
- **SRv6 LAN End.X SID Sub-TLV**: Advertises adjacency-level End.X SIDs on broadcast or multi-access LAN links, binding each SID to a specific neighbor Router ID.

### 3. PrefixOptions AC-Bit (Anycast Flag)

- Introduces the **AC-bit** in OSPFv3 PrefixOptions to signal that an advertised prefix or SRv6 locator is configured as an anycast address.
- **Mutual Exclusion**: The AC-bit MUST NOT be set simultaneously with the N-bit (node flag).
- **Conflict Resolution**: If a router receives inconsistent prefix advertisements regarding anycast vs. node reachability, the prefix reachability advertisement takes precedence.

## Operational and Implementation Considerations

- **Backward Compatibility**: Non-SRv6 OSPFv3 routers ignore unknown Extended LSAs and TLVs per standard OSPFv3 extensibility rules, enabling incremental deployment.
- **Loop Avoidance and Reachability**: Locators are installed in the IPv6 forwarding plane as standard prefixes so transit nodes without SRv6 awareness can forward packets toward the advertising SRv6 endpoint.
- **Verification**: Implementations should validate 16-octet SID alignment, zeroed reserved fields on origination, and mutual exclusion of AC-bit and N-bit flags.

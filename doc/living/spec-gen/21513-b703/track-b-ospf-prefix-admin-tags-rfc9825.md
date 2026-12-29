# Track B (B931-B933): Extensions to OSPF for Advertising Prefix Administrative Tags (RFC 9825)

- **Batch**: `21513-b703` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9825](https://www.rfc-editor.org/info/rfc9825/) -- _Extensions to OSPF for Advertising Prefix Administrative Tags_ (Proposed Standard, July 2025, IETF LSR WG; A. Lindem, Ed., P. Psenak, Y. Qu; DOI `10.17487/RFC9825`)

## 1. Sub-TLV Encodings and Code Points (B931)

RFC 9825 extends OSPFv2 and OSPFv3 to advertise one or more 32-bit unsigned Administrative Tags for all prefix types (intra-area, inter-area, AS-External, NSSA, and SRv6 locators). 64-bit tags were explicitly discarded.

| Protocol / Parent TLV                           | Sub-TLV Type | RFC Reference | Notes                                      |
| ----------------------------------------------- | ------------ | ------------- | ------------------------------------------ |
| OSPFv2 Extended Prefix TLV                      | `13`         | RFC 7684      | Carries `N >= 1` 32-bit tags               |
| OSPFv3 E-LSA Prefix TLVs (Intra/Inter/External) | `39`         | RFC 8362      | `L2BM = X` (not applicable to L2 Bundle)   |
| OSPFv3 SRv6 Locator LSA                         | `6`          | RFC 9513      | Tags SRv6 locator prefixes                 |
| BGP-LS Export                                   | TLV `1153`   | RFC 9552      | IGP Route Tag TLV for controller telemetry |

### Wire Validation Rules

- The Sub-TLV `Length` field **MUST** be a non-zero multiple of 4 octets (`Length > 0` and `Length % 4 == 0`).
- If `Length == 0` or `Length % 4 != 0`, receiving routers **MUST** ignore the Sub-TLV and **SHOULD** emit a rate-limited log entry.
- Implementations **MUST** support at least one administrative tag for every prefix type.
- For AS-External and NSSA LSAs, the legacy 32-bit external route tag field **MUST** carry the first configured tag to preserve backward compatibility with non-upgraded routers.

## 2. Tag Ordering, Propagation, and ECMP Semantics (B932)

1. **Autonomous Semantics with Order Preservation**:
   - Administrative tags are autonomous values with no protocol-defined precedence or ordering semantics between tags.
   - Nonetheless, Area Border Routers (ABRs) **MUST** preserve the advertised tag order when propagating tags across area boundaries.
2. **Summarization Rules**:
   - Area summaries, NSSA summaries, and redistribution summaries **SHOULD NOT** inherit administrative tags from their constituent component prefixes; summary tags are explicitly configured on the summary range.
3. **ECMP Tag Propagation (`Section 4.1`)**:
   - When multiple equal-cost paths contribute to a prefix, routers **MUST** associate tags from at least one contributing LSA.
   - To keep deterministic cross-vendor behavior, implementations are **RECOMMENDED** to process contributing LSAs in ascending order of originator Router-ID.

## 3. YANG 1.1 Data Model and Security Controls (B933)

RFC 9825 defines the NMDA-compliant (RFC 8342) YANG 1.1 module `ietf-ospf-admin-tags@2025-07-31`:

- **Namespace**: `urn:ietf:params:xml:ns:yang:ietf-ospf-admin-tags`
- **Prefix**: `ospf-admin-tags`
- **Augmented Modules**: `ietf-ospf` (RFC 9129), `ietf-ospfv3-extended-lsa`, and `ietf-routing`
- **Key Augmented Subtrees**:
  - `local-prefix-admin-tags` (local prefix tag assignment)
  - Area `ranges/range/admin-tags` (explicit summary range tags)
  - `local-rib` (operational RIB tag visibility)
  - OSPF LSA database (received/originated Sub-TLV 13 / 39 / 6 inspection)
- **Management Security**: Access via NETCONF/RESTCONF **MUST** use a secure transport (SSH, TLS, or QUIC) with mutual authentication and NACM (RFC 8341) access control to prevent unauthorized routing-policy manipulation via forged tags.

## 4. Verification Checklist

- [ ] Verify parser accepts non-zero multiples of 4 octets and rejects/ignores `Length == 0` or `Length % 4 != 0` with rate-limited logging.
- [ ] Verify legacy AS-External/NSSA tag field mirrors tag[0] while Sub-TLV 13/39 carries the full ordered list.
- [ ] Verify ABR propagation preserves tag order, summary ranges do not auto-inherit component tags, and ECMP selection follows ascending Router-ID order.
- [ ] Verify YANG module `ietf-ospf-admin-tags@2025-07-31` augments `local-prefix-admin-tags`, area `ranges`, `local-rib`, and LSA database nodes under NACM.

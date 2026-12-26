# RFC 9983: OSPFv2 Anycast Property Advertisement

- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** LSR / RTG
- **Published:** May 2026
- **Authors:** R. Chen (ZTE), D. Zhao (ZTE), P. Psenak (Cisco), K. Talaulikar (Cisco), C. Lin (New H3C)
- **DOI:** 10.17487/RFC9983
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9983/

## 1. Overview and Scope

RFC 9983 defines the **AC-Flag** (Anycast Flag) in the OSPFv2 Extended Prefix TLV (RFC 7684) so routers can explicitly advertise that an IPv4 prefix is configured as anycast. This brings OSPFv2 into parity with IS-IS (RFC 9352) and OSPFv3 (RFC 9513), enabling Segment Routing, TI-LFA, and path computation consumers to distinguish anycast prefixes from node-specific prefixes even when only a single node currently advertises the prefix.

RFC 9983 also defines a YANG 1.1 augmentation module (`ietf-ospf-anycast-flag`) to configure and expose the anycast property on OSPFv2 interfaces.

## 2. AC-Flag Allocation and Semantics (Section 2)

### 2.1 Bit Allocation

- **Registry:** OSPFv2 Extended Prefix TLV Flags (RFC 7684 Section 2.1)
- **Bit Value:** `0x10`
- **Flag Name:** `AC-Flag` (Anycast Flag)

### 2.2 Advertisement and Reception Rules

1. **Setting the Flag:** A router MUST set `AC-Flag` (`1`) when the advertised prefix is configured as anycast, and MUST clear `AC-Flag` (`0`) otherwise.
2. **Mutual Exclusion with `N-flag`:** `AC-Flag` and `N-flag` (Node Flag, RFC 7684 Section 2.1) MUST NOT both be set for the same prefix.
   - If a receiver observes an OSPFv2 Extended Prefix TLV with both `AC-Flag` and `N-flag` set, it MUST treat this as a configuration anomaly, MUST ignore the `N-flag`, and SHOULD log the conflict (with rate limiting).
3. **Inter-Area Preservation:** When an Area Border Router (ABR) re-advertises a prefix via an OSPFv2 Extended Prefix Opaque LSA into another area, the `AC-Flag` MUST be preserved.
4. **Multi-Origin Resolution:** If at least one advertising router sets `AC-Flag` for a prefix, receivers treat the prefix as anycast. A prefix advertised by a single router without `AC-Flag` set is treated as node-specific.

## 3. BGP-LS Propagation (Section 3)

Because the BGP-LS Prefix Attribute Flags TLV (RFC 9085) directly inherits the flag bit definitions of the OSPFv2 Extended Prefix TLV Flags registry (RFC 7684), `AC-Flag` (`0x10`) is automatically carried into BGP-LS without defining a new BGP-LS TLV.

## 4. YANG Data Model (Section 4)

RFC 9983 defines the YANG 1.1 module `ietf-ospf-anycast-flag@2026-05-19.yang`:

- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-ospf-anycast-flag`
- **Prefix:** `ospf-anycast-flag`
- **Identity:** `ac-flag` (base: `ospf:ospfv2-extended-prefix-flag`)
- **Augmentation Target:**
  `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol/ospf:ospf/ospf:areas/ospf:area/ospf:interfaces/ospf:interface`
  (gated by `when "derived-from-or-self(../../../../../../rt:type, 'ospf:ospfv2')"`)
- **Added Node:** `leaf anycast-flag` (`type boolean; default "false";`)
- **Validation Constraint:** Includes a `must` statement forbidding simultaneous `anycast-flag = 'true'` and `ospf:node-flag = 'true'` on the same interface.

## 5. Summary Table

| Aspect           | Specification                                                      |
| ---------------- | ------------------------------------------------------------------ |
| TLV & Registry   | OSPFv2 Extended Prefix TLV Flags (RFC 7684 Section 2.1)            |
| Flag Bit         | `0x10` (`AC-Flag`)                                                 |
| Conflict Rule    | `AC-Flag` + `N-flag` both set -> ignore `N-flag`, rate-limited log |
| Area Propagation | MUST preserve `AC-Flag` across inter-area re-advertisement         |
| BGP-LS Mapping   | Automatic via Prefix Attribute Flags TLV (RFC 9085)                |
| YANG Module      | `ietf-ospf-anycast-flag@2026-05-19.yang` (`ospf-anycast-flag`)     |

## 6. IANA Considerations (Section 5)

1. Allocates `0x10` (`AC-Flag`) in the `OSPFv2 Extended Prefix TLV Flags` registry.
2. Registers the XML namespace URI `urn:ietf:params:xml:ns:yang:ietf-ospf-anycast-flag` in the IETF XML Registry.
3. Registers `ietf-ospf-anycast-flag` (prefix `ospf-anycast-flag`, revision `2026-05-19`) in the YANG Module Names Registry.

## 7. Security Considerations (Section 6)

- **Protocol Security:** RFC 9983 does not change the underlying OSPFv2 security model (RFC 7684). Receivers must tolerate inconsistent deployment or misconfiguration (such as partial `AC-Flag` support or `AC-Flag`/`N-flag` collisions).
- **YANG / Management Security:** NETCONF and RESTCONF deployments MUST use mutually authenticated secure transports and enforce NACM (RFC 8341) access control on `anycast-flag` writes and reads, as unauthorized modification can alter traffic engineering, TI-LFA backup selection, or anycast routing behavior.

## 8. Implementation Checklist

- [ ] Encode and parse bit `0x10` (`AC-Flag`) in OSPFv2 Extended Prefix TLV Flags.
- [ ] Enforce mutual exclusion between `AC-Flag` and `N-flag` on local configuration and YANG validation (`must` constraint).
- [ ] On reception of both `AC-Flag` and `N-flag`, ignore `N-flag` and emit a rate-limited diagnostic log.
- [ ] Preserve `AC-Flag` during ABR inter-area Extended Prefix Opaque LSA re-advertisement.
- [ ] Propagate `0x10` transparently into BGP-LS Prefix Attribute Flags TLV (RFC 9085).
- [ ] Implement `ietf-ospf-anycast-flag@2026-05-19.yang` with NACM protection.

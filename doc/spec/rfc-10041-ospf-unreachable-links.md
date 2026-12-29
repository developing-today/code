# RFC 10041: Advertising Unreachable Links in OSPF

## Metadata

- **Document:** RFC 10041
- **Title:** Advertising Unreachable Links in OSPF
- **Status:** Proposed Standard (IETF Standards Track, LSR Working Group, Routing Area)
- **Published:** September 2026
- **DOI:** `10.17487/RFC10041`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10041/
- **Authors:** L. Gong, W. Cheng, C. Lin, A. Lindem, R. Chen
- **Updates:** RFC 5443 (LDP IGP Sync), RFC 6987 (OSPF Stub Router), RFC 8379 (OSPF Graceful Link Shutdown), RFC 8770 (Host Router Support for OSPFv2)
- **Key Normative References:** RFC 2328, RFC 4915, RFC 5340, RFC 5443, RFC 6987, RFC 7770, RFC 7950, RFC 8341, RFC 8349, RFC 8362, RFC 8379, RFC 8405, RFC 8770, RFC 9129, RFC 9350

## 1. Scope and Problem Statement

In OSPF (OSPFv2 RFC 2328 and OSPFv3 RFC 5340 / RFC 8362), certain links are provisioned exclusively for Traffic Engineering (TE) or Flexible Algorithms (Flex-Algo, RFC 9350 -- for example, Flex-Algo 128 optimizing a non-OSPF metric such as TE metric or delay) and MUST NOT carry normal best-effort Shortest Path First (SPF) traffic. Historically, `MaxLinkMetric` (`0xffff`) merely discouraged use as a last-resort path rather than excluding the link entirely. RFC 10041 repurposes `0xffff` as **`LSLinkInfinity`** (strictly unreachable in base SPF and OSPF-metric Flex-Algos) while introducing an area-wide capability negotiation mechanism and shifting last-resort/stub/graceful-shutdown metric signaling to **`MaxReachableLinkMetric` (`0xfffe`)**.

## 2. Protocol Mechanism and Backward Compatibility

### 2.1 Unreachable Link Metric (`LSLinkInfinity = 0xffff`)

A router marks a link as unreachable for base SPF (and any Flex-Algo using the OSPF metric) by advertising metric `0xffff` (`LSLinkInfinity`) in:

- **OSPFv2:** Router-LSA link metric field (RFC 2328).
- **OSPFv3:** Router-LSA metric field (RFC 5340) or Extended Router-LSA (`E-Router-LSA`) Router-Link TLV metric field (RFC 8362).

### 2.2 Area-Scoped Capability Negotiation

To prevent routing loops and blackholes during incremental deployment with legacy routers, RFC 10041 allocates a new bit in the IANA **OSPF Router Functional Capability Bits** registry carried in the area-scoped OSPF Router Information (RI) LSA (RFC 7770) Router Functional Capabilities TLV:

- **Bit `0`:** `Unreachable Link` (default: disabled / `false`).

**Area-Wide Activation Invariant:**

- A router MUST NOT treat `0xffff` links as unreachable in SPF unless **every** router that has a Router-LSA in the area's Link State Database (LSDB) advertises Router Functional Capabilities Bit `0`.
- Whenever the count of non-supporting routers in the area LSDB transitions between `0` and `> 0` (in either direction), supporting routers MUST trigger an area-wide SPF recalculation.

### 2.3 Updates to Existing OSPF Specifications (`MaxReachableLinkMetric = 0xfffe`)

Because `0xffff` now signals strict unreachability when Bit `0` is universally supported in an area, RFC 10041 defines **`MaxReachableLinkMetric = 0xfffe`** (65534) and updates four RFCs:

| Updated RFC | Mechanism                      | Required Change on Supporting Routers                                                                    |
| ----------- | ------------------------------ | -------------------------------------------------------------------------------------------------------- |
| RFC 5443    | LDP IGP Synchronization        | Advertise `0xfffe` (`MaxReachableLinkMetric`) instead of `0xffff` while waiting for LDP sync.            |
| RFC 6987    | OSPF Stub Router Advertisement | Advertise `0xfffe` (`MaxReachableLinkMetric`) on non-stub transit links when operating as a stub router. |
| RFC 8379    | OSPF Graceful Link Shutdown    | Advertise `0xfffe` (`MaxReachableLinkMetric`) instead of `0xffff` during graceful link shutdown.         |
| RFC 8770    | Host Router Support for OSPFv2 | Advertise `0xfffe` (`MaxReachableLinkMetric`) instead of `0xffff` for host router stub behavior.         |

Additionally, OSPF interface auto-costing (RFC 9129) MUST cap computed reachable link metrics at `0xfffe` so a normal high-cost link is never accidentally advertised as `LSLinkInfinity` (`0xffff`).

## 3. YANG 1.1 Data Models (Revision `2026-09-16`)

RFC 10041 defines three YANG 1.1 modules (RFC 7950) augmenting the base OSPF YANG model (RFC 9129):

1. **`iana-ospf-functional-cap-bits`**
   - Prefix: `iana-ospf-fc-bits`
   - IANA-Maintained: `Y` (mirrors the IANA `OSPF Router Functional Capability Bits` registry, initially defining identity/bit `0` for Unreachable Link).
2. **`ietf-ospf-functional-capability`**
   - Prefix: `ospf-fc`
   - Augments OSPFv2 `ri-opaque` and OSPFv3 `router-information` `router-capabilities-tlv` containers across link, area, and AS flooding scopes with `router-functional-capabilities/functional-capability*` operational state.
3. **`ietf-ospf-unreachable-links`**
   - Prefix: `ospf-unreach-link`
   - Augments `ospf:area` with `unreachable-link-advertisement/enabled` (boolean, default `false`).
   - Augments `ospf:interface` with `advertise-unreachable-link` (boolean, default `false`), guarded by a YANG `must` constraint requiring the enclosing area's `unreachable-link-advertisement/enabled` to be `true`.

## 4. Security Considerations

- **Capability Flapping DoS:** A compromised router in an area could repeatedly advertise and withdraw Router Functional Capabilities Bit `0`, forcing all routers in the area to transition between legacy and unreachable-link modes and run repeated SPF recalculations. Deployments are RECOMMENDED to enable OSPF SPF Back-Off Delay (RFC 8405).
- **YANG Management Plane Security:** Writable nodes (`unreachable-link-advertisement/enabled`, `advertise-unreachable-link`) can isolate transit links or disrupt traffic engineering if altered by an unauthorized party; readable operational nodes expose topology policy. All management access MUST use secure transport (SSH, TLS 1.3, or QUIC with mutual authentication) and enforce Network Configuration Access Control Model (NACM, RFC 8341) rules.

## 5. Conformance Checklist

- [ ] Advertise and parse Router Functional Capabilities TLV Bit `0` (`Unreachable Link`) in area-scoped RI LSAs (RFC 7770), defaulting to disabled.
- [ ] Gate `0xffff` (`LSLinkInfinity`) SPF exclusion on 100% area-wide Bit `0` support across all routers with a Router-LSA in the area LSDB, triggering SPF on `0 <-> >0` transitions.
- [ ] Replace `0xffff` with `0xfffe` (`MaxReachableLinkMetric`) for RFC 5443, RFC 6987, RFC 8379, RFC 8770, and cap RFC 9129 auto-costing at `0xfffe`.
- [ ] Implement the three YANG 1.1 modules (`iana-ospf-functional-cap-bits`, `ietf-ospf-functional-capability`, `ietf-ospf-unreachable-links`) including the interface-to-area `must` constraint.
- [ ] Enforce RFC 8405 SPF back-off and RFC 8341 NACM over mutually authenticated transport.

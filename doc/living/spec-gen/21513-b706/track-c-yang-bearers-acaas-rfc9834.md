# Track C (C934-C936): YANG Data Models for Bearers and Attachment Circuits as a Service (ACaaS) (RFC 9834)

- **Batch**: `21513-b706` (`offset-producer-seat`)
- **Primary Source**: [RFC 9834](https://www.rfc-editor.org/rfc/rfc9834.txt) (*YANG Data Models for Bearers and Attachment Circuits as a Service (ACaaS)*, Proposed Standard, September 2025, IETF OPSAWG; M. Boucadair, Ed., R. Roberts, Ed., O. Gonzalez de Dios, S. Barguil, B. Wu)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## C934: Core Contract and Service Model Architecture

RFC 9834 defines two NMDA-compliant (RFC 8342) YANG 1.1 service modules that decouple bearer and attachment circuit (AC) lifecycle management from core VPN or RFC 9543 Network Slice services:

1. **`ietf-bearer-svc@2025-09-29`** (namespace `urn:ietf:params:xml:ns:yang:ietf-bearer-svc`, prefix `bearer-svc`): Exposes physical or logical customer-to-provider links (Ethernet, wireless, IEEE 802.1AX LAG) via `/locations` (filtered by `name` and `peer-as`, using AS 0 per RFC 7607 when no ASN exists) and `/bearers`. Supports `placement-constraints` (forbidding `vpn-common:bearer-diverse` and `vpn-common:same-bearer` via `must`), Parent/Child bearer LAG hierarchies (`bearer-parent-ref`, read-only `bearer-lag-member`), physical-layer synchronization (`sync-phy-capable`, `sync-phy-enabled`, `sync-phy-type` including `sync-e` per ITU-T G.781), `customer-point` identification (`device-id`, `site-id`, `site-and-device-id`, `custom`), `test-only` feasibility checks, server-assigned `bearer-reference` (`{ac-common:server-assigned-reference}?`), and bound `ac-svc-ref` lists.
2. **`ietf-ac-svc@2025-09-29`** (namespace `urn:ietf:params:xml:ns:yang:ietf-ac-svc`, prefix `ac-svc`): Exposes customer-facing ACaaS without leaking internal provider node/PE mappings. Organizes reusable policies under `specific-provisioning-profiles` (`encryption`, `qos`, `failure-detection`, `forwarding`, `routing` profile identifiers, protected by `nacm:default-deny-write`), `service-provisioning-profiles` (`service-profile-identifier`, `nacm:default-deny-write`), and `attachment-circuits` (`ac-group-profile`, `placement-constraints`, and `ac` list).
3. **Parent/Child AC Inheritance and Lifecycle**: A Child AC references one or more non-overlapping Parent ACs via `parent-ref` (read-only `child-ref` on the parent). Deleting a Parent AC MUST delete all bound Child ACs. Per-`ac` timing constraints (`requested-start`, `requested-stop`) override container-level values, and `admin-status` remains independent of observed `oper-status`.

## C935: Connectivity, Routing, OAM, Security, and Service Subtrees

- **Layer 2 (`l2-connection`, `{ac-common:layer2-ac}?`)**: Encapsulation (`dot1q`, `priority-tagged`, `qinq`), `l2-service` choice (`l2-tunnel-service` for pseudowire/VPLS/VXLAN or `l2vpn-id` for IRB), and `bearer-reference`.
- **Layer 3 (`ip-connection`, `{ac-common:layer3-ac}?`)**: Dual-stack `ipv4`/`ipv6` static or dynamic addressing (number-based, explicit address pools, provider DHCP, or DHCP relay) with per-static-address BFD `failure-detection-profile`, plus extensible `l3-tunnel-service`.
- **Routing (`routing-protocols`)**: Multi-instance `routing-protocol` list supporting static (`ipv4-lan-prefix`/`ipv6-lan-prefix` with BFD and `service-status`), BGP (`peer-groups` and `neighbor` with RFC 9234 `role`, `bgp-max-prefix`, TCP-AO RFC 5925 / MD5 keychains, `server-reference`, and BFD), OSPF (IPv4/IPv6, `area-id`, `metric`, auth trailer), IS-IS (`area-address`), RIP (RIPv2/RIPng), and VRRPv3 (RFC 9568, no auth node).
- **OAM, Security, and Service**: BFD `session` list (`local-address`, `remote-address`, `profile`, `holdtime`), Layer 2/Layer 3 `encryption` with provider profile or customer RFC 8177 key chain, Layer 2 `mtu`, directional bandwidth (`svc-pe-to-ce-bandwidth`, `svc-ce-to-pe-bandwidth` with CIR/CBS/EIR/EBS/PIR/PBS), QoS profiles, and ACL forwarding profiles.

## C936: Verification and Integration Notes for `developing-today/code`

- **Contractual Invariants**: Verify `nacm:default-deny-write` protection on both profile containers, strict tenant isolation so customers cannot read or mutate sibling `customer-name`/`customer-point`/`keying-material` nodes, and Parent-to-Child cascade deletion semantics.
- **Cross-Model Alignment**: Complements `ietf-ac-common` (RFC 9833), `ietf-ac-ntw` (RFC 9835), and `ietf-ac-glue` (RFC 9836) across multi-provider and recursive service-broker topologies.

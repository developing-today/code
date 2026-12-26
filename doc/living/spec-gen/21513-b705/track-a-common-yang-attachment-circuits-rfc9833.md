# Track A Living Spec: Common YANG Data Model for Attachment Circuits (RFC 9833)

- Batch: `21513-b705`
- Cells: `A934`, `A935`, `A936`
- Primary Source: RFC 9833, *A Common YANG Data Model for Attachment Circuits* (Proposed Standard, September 2025, IETF OPSAWG; M. Boucadair, Ed., R. Roberts, Ed., O. Gonzalez de Dios, S. Barguil, B. Wu; https://www.rfc-editor.org/info/rfc9833/)
- Related Standards: RFC 7950 (YANG 1.1), RFC 8177 (Key Chains), RFC 8341 (NACM), RFC 8342 (NMDA), RFC 9181 (`ietf-vpn-common`), RFC 9234 (BGP Roles), RFC 9834, RFC 9835, RFC 9836

## Module Registration & Architecture

RFC 9833 defines the reusable NMDA-compliant YANG 1.1 module **`ietf-ac-common`** (`revision 2025-09-29`, prefix `ac-common`, XML namespace `urn:ietf:params:xml:ns:yang:ietf-ac-common`). It exposes no top-level data nodes or RPCs itself; instead, it supplies shared features, identities, typedefs, and groupings imported by `ietf-bearer-svc` and `ietf-ac-svc` (RFC 9834), `ietf-ac-ntw` (RFC 9835), and indirectly bound to LxSM/LxNM via `ietf-ac-glue` (RFC 9836).

## Features, Identities & Typedefs

- **Features**: `layer2-ac` (L2 AC support), `layer3-ac` (L3 AC support), `server-assigned-reference` (controller/router-generated resource references such as bearer IDs).
- **Key Identities**:
  - `address-allocation-type`: `provider-dhcp`, `provider-dhcp-relay`, `provider-dhcp-slaac` (IPv6-only), `static-address`, `slaac` (IPv6-only), `dynamic-infra`.
  - `local-defined-next-hop`: `discard`, `local-link`.
  - `l2-tunnel-type`: `pseudowire`, `vpls`, `vxlan`; `l3-tunnel-type`: `ip-in-ip`, `ipsec`, `gre`.
  - `precedence-type`: `primary`, `secondary`; `role`: `uni`, `nni`, `public-nni`.
  - Extended `vpn-common:administrative-status`: `awaiting-validation`, `awaiting-processing`, `admin-prohibited`, `rejected`.
  - `bgp-role` (per RFC 9234): `provider`, `client`, `rs`, `rs-client`, `peer`.
- **Typedefs**: `predefined-next-hop` (`identityref` to `local-defined-next-hop`), `area-address` (regex `[0-9A-Fa-f]{2}(\.[0-9A-Fa-f]{4}){0,6}`).

## Reusable Groupings & Validation Invariants

1. **Lifecycle & Profiles**: `service-status` (`admin-status` + read-only `oper-status` with timestamps), `op-instructions` (`requested-start/stop` vs read-only `actual-start/stop`), and `ac-profile-cfg` (`valid-provider-identifiers` for encryption, QoS, failure-detection, forwarding, and routing profiles, protected by `nacm:default-deny-write`).
2. **Layer 2 Encapsulations & Tunnels**: `dot1q` (`cvlan-id` `1..4094`), `priority-tagged`, `qinq` (`svlan-id` and `cvlan-id` `1..4094`), plus `pseudowire`, `vpls`, `vxlan`, and `l2-tunnel-service` (with `when` guards matching `derived-from-or-self(../type, ...)`).
3. **Layer 3 Connections**: `ipv4-allocation-type` (`prefix-length` `0..32`, with a `must` constraint rejecting `slaac` and `provider-dhcp-slaac`), `ipv6-allocation-type` (`0..128`), `ipv4/ipv6-connection-basic`, and full `ipv4/ipv6-connection` (supporting `dynamic` pools/counts, `provider-dhcp` server/relay, `dhcp-relay`, and user-ordered `static-addresses`).
4. **Routing, OAM & QoS**: `bgp-authentication` (TCP-AO via RFC 5925/8177 key-chain, MD5 key-chain, or explicit ASCII key), `ospf/isis/rip-authentication`, `bgp-peer-group-without-name` / `with-name`, `ospf-basic` / `isis-basic`, `ipv4/ipv6-static-rtg`, `bfd` (`holdtime` in ms), `redundancy-group`, and `bandwidth-parameters` / `bandwidth-per-type` (`cir`/`eir`/`pir` in bps; `cbs`/`ebs`/`pbs` in bytes; per-CoS or other).

## Security & Conformance Targets

- NETCONF/RESTCONF transport MUST use SSH, TLS 1.3, or QUIC with mutual authentication and NACM access control.
- Explicit routing keys are ASCII strings only (not hex) for device-module compatibility (RFC 8695); inheriting modules must document privacy sensitivities on `ipv4/ipv6-lan-prefixes` and key material.

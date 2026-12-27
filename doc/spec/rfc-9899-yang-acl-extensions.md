# RFC 9899: Extensions to the YANG Data Model for Access Control Lists (ACLs)

- **RFC:** 9899 (Proposed Standard, IETF NETMOD WG / OPS Area)
- **Published:** December 2025
- **Authors:** O. Gonzalez de Dios, S. Barguil, M. Boucadair, Q. Wu
- **Augments:** RFC 8519 (`ietf-access-control-list`)
- **DOI:** `10.17487/RFC9899`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9899/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9899 defines the NMDA-compliant (RFC 8342) YANG 1.1 module **`ietf-acl-enh`** (revision `2025-12-22`, namespace `urn:ietf:params:xml:ns:yang:ietf-acl-enh`, prefix `acl-enh`), which augments RFC 8519 (`ietf-access-control-list`) to address operational limitations in large-scale filtering, DDoS mitigation (RFC 9132), and BGP Flow Spec (RFC 8955/8956) mapping.

It also defines initial versions of three IANA-maintained YANG modules:

- `iana-icmpv4-types` (`urn:ietf:params:xml:ns:yang:iana-icmpv4-types`)
- `iana-icmpv6-types` (`urn:ietf:params:xml:ns:yang:iana-icmpv6-types`)
- `iana-ipv6-ext-types` (`urn:ietf:params:xml:ns:yang:iana-ipv6-ext-types`)

## 2. Reusable Defined Sets (`/acl:acls/acl-enh:defined-sets`)

The `defined-sets` container (tagged with `nacm:default-deny-write`) decouples rule authoring from list management and supports network-wide reuse across devices:

- **`ipv4-prefix-sets` / `ipv6-prefix-sets`:** Named lists of `inet:ipv4-prefix` / `inet:ipv6-prefix` referenced via `source-ipv4-prefix-list`, `destination-ipv4-prefix-list`, `source-ipv6-prefix-list`, and `destination-ipv6-prefix-list`.
- **`port-sets`:** Named lists of port ranges or operator-qualified ports (`packet-fields:port-range-or-operator`) referenced by `source-tcp-port-set`, `destination-tcp-port-set`, `source-udp-port-set`, and `destination-udp-port-set`.
- **`protocol-sets`:** Named lists of `union { uint8; string; }` (protocol number or name) referenced by `protocol-set` in IPv4/IPv6 matches.
- **`icmpv4-type-sets` / `icmpv6-type-sets`:** Named sets keyed by IANA-maintained `icmpv4-type` / `icmpv6-type` with optional `code` (`uint8`) and `rest-of-header` (`binary`).
- **`aliases`:** Composite named targets combining `vlan*`, `prefix*`, `port-range*` (`lower-port`..`upper-port` with `must '. >= ../lower-port'`), `protocol*`, `fqdn*`, and `uri*`, referenced via `alias-name*` under `acl:matches`.

## 3. Enhanced Match Criteria and Features

`ietf-acl-enh` declares five optional YANG `feature` flags: `match-on-payload`, `match-on-vlan-filter`, `match-on-isid-filter`, `match-on-alias`, and `match-on-mpls`.

### 3.1 Bitmask Operators (`typedef operator`)

Bitfield `bits { not (0); match (1); any (2); }`:

- `match`: `(data & value) == value`
- `any`: `(data & value) != 0`
- `not`: logical negation of the operation
- **Invariant:** `any` and `match` MUST NOT be set simultaneously.

### 3.2 TCP Flags, IPv4/IPv6 Fragments, and IPv6 Extension Headers

- **TCP Flags (`flags-bitmask`):** Supports `operator` plus `choice mode` (`explicit-tcp-flag*` using identities `ack`, `syn`, `fin`, `urg`, `psh`, `rst`, `ece`, `cwr`, `ae` derived from `tcp-flag`; or `builtin` `uint16` `bitmask` covering the last 4 bits of byte 13 and byte 14 of the TCP header). Enforces `must 'not(../acl:flags)'` -- clients MUST NOT set both `flags-bitmask` and RFC 8519 `flags` in the same request.
- **Fragments (`ipv4-fragment`, `ipv6-fragment`):** Uses `fragment-fields` (`operator` default `"match"`, `type` bitfield `fragment-type`: `df` (0, MUST be 0 for IPv6), `isf` (1), `ff` (2), `lf` (3)). `ipv4-fragment` enforces `must 'not(../acl:flags)'`.
- **IPv6 Extension Headers:** Adds `extension-header` (`iana-ipv6-ext-types:ipv6-extension-header-type`) under IPv6 matches.

### 3.3 Payload, MPLS, VLAN, and I-SID Matching

- **Payload-Based Filtering (`pattern`, feature `match-on-payload`):** Matches a `binary` `pattern` using `operator` (default `"match"`) starting at `offset` (`layer2`, `layer3`, `layer4`, or `payload`) plus `length` ignored bytes (`uint16`, units `"bytes"`). Supports QUIC, tunnels, and IP-in-IP inspection.
- **MPLS Header Matching (`mpls-values`, feature `match-on-mpls`, identity `mpls-acl-type`):** Matches `traffic-class` (`0..7`), `label-position` (`top` or `bottom`), `lower-label-range` / `upper-label-range` (`rt-types:mpls-label`), `label-block-name`, and `ttl-value` (`uint8`).
- **VLAN Filtering (`vlan-filter`, feature `match-on-vlan-filter`):** Under `acl:l2`, matches `frame-type` and either a `range` (`lower-vlan <= upper-vlan`) or `operator` (`default "eq"`) + `vlan*` (`uint16`).
- **I-SID Filtering (`isid-filter`, feature `match-on-isid-filter`):** Under `acl:l2` for EVPN-PBB (IEEE 802.1ah), matches either a `range` (`lower-isid <= upper-isid`) or `operator` (`default "eq"`) + `isid*` (`uint16`).

## 4. Complementary Actions (`/acl:acls/.../acl:actions`)

- **`rate-limit`:** `decimal64 { fraction-digits 2; }` in `bytes per second`, gated by `when "../acl:forwarding = 'acl:accept'"`.
- **`log-action`:** `log-type` (base `log-types`, identity `local-log`) and `log-id` (`when derived-from-or-self(../log-type, 'acl-enh:local-log')`).
- **`counter-action`:** `counter-type` (base `counter-type`, identity `counter-name`) and `counter-name*` (`when derived-from-or-self(../counter-type, 'acl-enh:counter-name')`).
- Scope: RFC 9899 supports local actions only.

## 5. Security and IANA Considerations (Sections 5-6)

- **Security (Section 5):** Accessed via NETCONF (RFC 6241) or RESTCONF (RFC 8040) over secure transport (SSH/TLS/QUIC) with mutual authentication and NACM (RFC 8341). `defined-sets` is marked `nacm:default-deny-write` because unauthorized writes can permit hostile traffic or cause DoS, and unauthorized reads can expose internal topology and protected assets. Pattern matching is deterministic for unencrypted traffic; encrypted traffic requires an unvarying pattern. The three IANA type modules define types only and expose no writable or operational state nodes.
- **IANA (Section 6):** Registers four XML namespaces in the IETF XML Registry (`urn:ietf:params:xml:ns:yang:{ietf-acl-enh,iana-icmpv4-types,iana-icmpv6-types,iana-ipv6-ext-types}`) and four modules in `YANG Module Names` (`ietf-acl-enh` Maintained by IANA: `N`; the three `iana-*` modules Maintained by IANA: `Y`, synchronized automatically from IANA's ICMPv4, ICMPv6, and IPv6 Extension Header registries without unassigned/reserved/private values).

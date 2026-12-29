# RFC 10096 -- A YANG Data Model for the Virtual Router Redundancy Protocol (VRRP)

- Source: [RFC 10096](https://www.rfc-editor.org/info/rfc10096/) (Proposed Standard, December 2026; obsoletes RFC 8347)
- Authors: A. Lindem (Ed.), X. Liu, A. Kyparlis, R. Parikh, M. Zhang (IETF RTGWG)
- Module: `ietf-vrrp@2026-12-09.yang` (YANG 1.1, namespace `urn:ietf:params:xml:ns:yang:ietf-vrrp`, prefix `vrrp`)
- Tracking: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Obsoletion of RFC 8347

RFC 10096 defines a Network Management Datastore Architecture (NMDA, RFC 8342) compliant YANG 1.1 device data model (`ietf-vrrp`) for configuring, managing, monitoring, and receiving notifications from Virtual Router Redundancy Protocol version 2 (IPv4, RFC 3768) and version 3 (IPv4 and IPv6, RFC 9568). It obsoletes RFC 8347 in a single non-backward-compatible revision (`2026-12-09`) to align terminology with RFC 9568 and IETF inclusive language guidelines.

Key schema changes from RFC 8347:

- Inclusive-language renames: `new-master-reason-type` -> `new-active-reason-type`, enum `not-master` -> `not-active`, identity `master` -> `active`, `vrrp-event-master-timeout` -> `vrrp-event-active-timeout`, `vrrp-event-lower-priority-master` -> `vrrp-event-lower-priority-active`, state leaves `master-down-interval` -> `active-down-interval`, `new-master-reason` -> `new-active-reason`, `master-transitions` -> `active-transitions`, notification `vrrp-new-master-event` -> `vrrp-new-active-event`, and notification leaf `master-ip-address` -> `active-ip-address`.
- New operational leaf `effective-priority` (`uint8` range `1..255`, `config false`) added to `vrrp-state-attributes` reflecting address ownership (always `255` for the owner) or local policy and tracking decrements (clamped to a minimum of `1`, never `0`).
- New identity `invalid-type-error` derived from `vrrp-error-virtual-router` paired with `invalid-type-pkts-rcvd`.
- Removal of `choice advertise-interval-choice` from `vrrp-ipv4-attributes`: `advertise-interval-sec` (default `1` second for `vrrp-v2`) and `advertise-interval-centi-sec` (default `100` centiseconds for `vrrp-v3`) are now direct mutually exclusive sibling leaves guarded by `when` statements so default values apply automatically in NETCONF `report-all` retrievals.
- Widening of `active-transitions` from a 32-bit counter to `yang:counter64`.

## 2. Module Imports, Features, and Identities

Imports:

- `ietf-inet-types` (`inet`, RFC 9911)
- `ietf-yang-types` (`yang`, RFC 9911)
- `ietf-interfaces` (`if`, RFC 8343)
- `ietf-ip` (`ip`, RFC 8344)

Optional features:

- `validate-interval-errors`: guards `interval-errors` counter when validating received advertisement intervals against local configuration.
- `validate-address-list-errors`: guards `address-list-errors` counter when validating received address lists against local virtual addresses.

Identity hierarchies:

- `vrrp-version`: `vrrp-v2`, `vrrp-v3`.
- `vrrp-state-type`: `initialize`, `backup`, `active`.
- `vrrp-event-type`: `vrrp-event-none`, `vrrp-event-startup`, `vrrp-event-shutdown`, `vrrp-event-higher-priority-backup`, `vrrp-event-active-timeout`, `vrrp-event-interface-up`, `vrrp-event-interface-down`, `vrrp-event-no-primary-ip-address`, `vrrp-event-primary-ip-address`, `vrrp-event-no-virtual-ip-addresses`, `vrrp-event-virtual-ip-addresses`, `vrrp-event-preempt-hold-timeout`, `vrrp-event-lower-priority-active`, `vrrp-event-owner-preempt`.
- `vrrp-error-global`: `checksum-error`, `ip-ttl-error` (TTL/Hop Limit != 255), `version-error`, `vrid-error`.
- `vrrp-error-virtual-router`: `invalid-type-error`, `address-list-error`, `interval-error`, `packet-length-error`.

## 3. Data Tree and Augmentations

1. Global operational container `/vrrp:vrrp` (`config false`):
   - `virtual-routers` (`uint32`), `interfaces` (`uint32`).
   - `statistics`: `discontinuity-datetime`, `checksum-errors`, `version-errors`, `vrid-errors`, `ip-ttl-errors` (all `counter64`).
2. IPv4 augmentation `/if:interfaces/if:interface/ip:ipv4/vrrp:vrrp/vrrp-instance[vrid]`:
   - Common config: `vrid` (`1..255`), `version` (mandatory), `log-state-change` (default `false`), `preempt/{enabled (true), hold-time (0s)}`, `priority` (`1..254`, default `100`), `accept-mode` (VRRPv3 only, default `false`).
   - Intervals: `advertise-interval-sec` (`1..254`, default `1`, VRRPv2) and `advertise-interval-centi-sec` (`1..4095`, default `100`, VRRPv3).
   - Tracking: `track/interfaces/interface[interface]` (must have `ip:ipv4`) and `track/networks/network[prefix]` (`inet:ipv4-prefix`) with `priority-decrement` (`1..254`, default `10`).
   - Virtual addresses: `virtual-ipv4-addresses/virtual-ipv4-address[ipv4-address]` (`max-elements 16`).
3. IPv6 augmentation `/if:interfaces/if:interface/ip:ipv6/vrrp:vrrp/vrrp-instance[vrid]`:
   - Enforces `must "derived-from-or-self(version, 'vrrp:vrrp-v3')"`.
   - Uses `advertise-interval-centi-sec` (`1..4095`, default `100`), IPv6 interface/prefix tracking, and `virtual-ipv6-addresses` (`max-elements 16`; first address MUST be IPv6 link-local).
   - Note: IPv6 Neighbor Solicitations and Neighbor Advertisements MUST NOT be dropped when `accept-mode` is `false`.
4. Per-instance operational state (`vrrp-state-attributes`):
   - `state`, `is-owner`, `effective-priority`, `last-adv-source`, `up-datetime`, `active-down-interval` (centiseconds), `skew-time` (microseconds), `last-event`, `new-active-reason`, and per-instance `statistics` counters.

## 4. Notifications and Security

Notifications:

- `vrrp-new-active-event`: mandatory `active-ip-address` and `new-active-reason` (`not-active`, `priority`, `preempted`, `no-response`).
- `vrrp-protocol-error-event`: mandatory `protocol-error-reason` (`vrrp-error-global`).
- `vrrp-virtual-router-error-event`: mandatory `interface`, `choice ip-version` (`ipv4/vrid` or `ipv6/vrid` leafref), and `virtual-router-error-reason` (`vrrp-error-virtual-router`).

Security and IANA:

- Access via NETCONF (RFC 6241) or RESTCONF (RFC 8040) MUST use a secure transport (SSH, TLS 1.3, QUIC) with mutual authentication and NACM (RFC 8341) access control on writable/readable `/vrrp:vrrp` and per-interface `vrrp-instance` subtrees.
- IANA registers XML namespace `urn:ietf:params:xml:ns:yang:ietf-vrrp` and YANG module `ietf-vrrp` referencing RFC 10096.

# RFC 10083: A YANG Data Model for Automatic Multicast Tunneling (AMT)

- **Document:** RFC 10083 (Proposed Standard, November 2026)
- **Authors:** Y. Liu (Ed.), C. Lin (Ed.), Z. Zhang, X. Geng, V. Kumar Nagaraj
- **Working Group / Area:** MBONED (MBONE Deployment) / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10083/
- **DOI:** https://doi.org/10.17487/RFC10083
- **Related Specifications:** RFC 7450 (AMT), RFC 8777 (DRIAD), RFC 7950 (YANG 1.1), RFC 8294, RFC 8341 (NACM), RFC 8343 (`ietf-interfaces`), RFC 8349 (`ietf-routing`), RFC 9907, RFC 9911, RFC 9984
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 10083 defines the YANG 1.1 device data model **`ietf-amt`** (`revision 2026-11-29`) for configuring and monitoring **Automatic Multicast Tunneling (AMT)** (RFC 7450) and **DNS Reverse IP AMT Discovery (DRIAD)** (RFC 8777). AMT encapsulates IP multicast traffic inside UDP/unicast tunnels from an **AMT Relay** (source side) to an **AMT Gateway** (receiver side) across unicast-only transit networks.

## 2. Module Identity, Imports, Features, and Identities

- **Module:** `ietf-amt` (`yang-version 1.1`), namespace `urn:ietf:params:xml:ns:yang:ietf-amt`, prefix `amt`.
- **Imports:** `ietf-inet-types` (`inet`, RFC 9911), `ietf-yang-types` (`yang`, RFC 9911), `ietf-routing-types` (`rt-types`, RFC 8294), `ietf-interfaces` (`if`, RFC 8343), `ietf-routing` (`rt`, RFC 8349).
- **Augmentation Target:** `/rt:routing/rt:control-plane-protocols` with presence container `amt`.
- **Features:**
  - `amt-relay`: Device supports AMT Relay functionality (RFC 7450 Section 4.1.3).
  - `amt-gateway`: Device supports AMT Gateway functionality (RFC 7450 Section 4.1.2).
- **Identities:**
  - `tunnel-state-base`: `initial`, `discovering`, `requesting`, `establishing`, `up`.
  - `discovery-method-base`: `by-amt-solicit` (RFC 7450 Section 5.1.1), `by-dns-reverse-ip` (RFC 8777).
- **Custom Typedef:** `ip-multicast-source-address` (union of `rt-types:ipv4-multicast-source-address` and `rt-types:ipv6-multicast-source-address`).

## 3. Data Model Structure

### 3.1 Relay Subtree (`amt/relay`, guarded by `if-feature amt-relay`)

- **`addresses/address [family]`:** Configures per-address-family `anycast-prefix` (`inet:ip-prefix` for Relay Discovery) and `local-address` (`inet:ip-address` for unicast tunnel communication).
- **`tunnel-limit` (`uint32`):** Maximum simultaneous endpoint Gateways served by the Relay.
- **`secret-key-rotation-interval` (`uint32`, units `minutes`):** Validity/rotation interval for the Relay private secret used to compute Response MACs (maximum recommended: 120 minutes per RFC 7450 Section 5.3.6).
- **`relay-dns-resource-records/record [source-address]`:** Configures DRIAD DNS RR entries (`precedence`, `d-bit` default `false`, `relay-type` enum `empty(0)|ipv4-address(1)|ipv6-address(2)|domain-name(3)`, `discovery-address` constrained by `must` to `ipv4-address`/`ipv6-address`, and `domain-name` constrained by `must` to `domain-name`).
- **`tunnels/tunnel [gateway-address gateway-port]` (`config false`):** Operational state per active tunnel including `local-address`, `local-port`, `state`, `multicast-flows/flow [source-address group-address]`, `multicast-group-num`, message counters (`request-message-count`, `membership-query-message-count`, `membership-update-message-count`), and `discontinuity-time`. Uses explicit `inet:ip-address` nodes rather than RFC 9984 `udp-client` grouping because AMT disallows domain names for Gateway endpoints.
- **`relay-message-statistics` (`config false`):** `received` (`relay-discovery`, `request`, `membership-update`, `teardown`), `sent` (`relay-advertisement`, `membership-query`), `error` (12 error counters including `invalid-mac`, `no-active-gateway`, `invalid-inner-header-checksum`, `gateways-timed-out`), and `discontinuity-time`.

### 3.2 Gateway Subtree (`amt/gateway`, guarded by `if-feature amt-gateway`)

- **`pseudo-interfaces/interface [name]`:** Configures logical AMT tunnel interfaces (`if:interface-ref`) with `discovery-method`, `relay-discovery-address`, `relay-address`, `relay-port`, read-only `local-address`/`local-port`, `upstream-interface`, timers/retries (`discovery-timeout`, `discovery-retrans-count`, `request-timeout`, `request-retrans-count`, `dest-unreach-retry-count`), operational `tunnel-state`, per-interface message counters, and `discontinuity-time`.
- **`gateway-message-statistics` (`config false`):** `discontinuity-time`, `received` (`relay-advertisement`, `membership-query`), and `sent` (`relay-discovery`, `request`, `membership-update`, `teardown`).

## 4. Operational, Security, and IANA Considerations

- **Address-Family Consistency (Section 5):** On Relays, `anycast-prefix` and `local-address` MUST match the entry's `family`. On Gateways, `relay-discovery-address`, `relay-address`, and `local-address` MUST belong to the same address family. Upon mismatch, devices **MUST** log an error/alarm and reject the inconsistent configuration.
- **Security (Section 6):** Access via NETCONF/RESTCONF requires secure transport (SSH/TLS/QUIC) and mutual authentication, with NACM (RFC 8341) restricting sensitive writable nodes -- especially `amt/relay/secret-key-rotation-interval` (write access **MUST** be restricted to authorized administrators and changes **SHOULD** be logged), `amt/relay/addresses/address`, `amt/relay/relay-dns-resource-records/record`, and `amt/gateway/pseudo-interfaces/interface`.
- **IANA (Section 7):** Registered XML namespace `urn:ietf:params:xml:ns:yang:ietf-amt` (RFC 3688) and YANG module `ietf-amt` (prefix `amt`, `Maintained by IANA? N`, RFC 10083).

## 5. Conformance Checklist

1. Augment `/rt:routing/rt:control-plane-protocols/amt` and advertise `amt-relay` and/or `amt-gateway` features accurately.
2. Enforce `must` constraints on `relay-dns-resource-records` (`discovery-address` vs. `domain-name`) and reject cross-address-family Relay/Gateway configurations with error logging.
3. Enforce NACM write protection and audit logging on `secret-key-rotation-interval` and tunnel endpoint subtrees.

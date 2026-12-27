# RFC 10083: A YANG Data Model for Automatic Multicast Tunneling (AMT)

- **Status:** Proposed Standard (November 2026)
- **Authors:** Y. Liu (Ed.), C. Lin (Ed.), Z. Zhang, X. Geng, V. Kumar Nagaraj (IETF MBONED)
- **Protocol References:** RFC 7450 (AMT), RFC 8777 (DRIAD), RFC 8349 (`ietf-routing`)
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc10083/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10083 defines a YANG 1.1 device data model (`ietf-amt@2026-11-29.yang`) for configuring and monitoring Automatic Multicast Tunneling (AMT, RFC 7450) relays and gateways, including DNS Reverse IP AMT Discovery (DRIAD, RFC 8777). The model augments `/rt:routing/rt:control-plane-protocols` from `ietf-routing` (RFC 8349) with a presence container `amt!`.

## 2. Module Metadata, Imports, Features, and Identities

- **Module Name:** `ietf-amt` (revision `2026-11-29`)
- **XML Namespace:** `urn:ietf:params:xml:ns:yang:ietf-amt`
- **Prefix:** `amt`
- **Imports:**
  - `ietf-inet-types` (RFC 9911)
  - `ietf-yang-types` (RFC 9911)
  - `ietf-routing-types` (RFC 8294)
  - `ietf-interfaces` (RFC 8343)
  - `ietf-routing` (RFC 8349)
- **Features:**
  - `amt-relay` -- device supports AMT Relay functionality
  - `amt-gateway` -- device supports AMT Gateway functionality
- **Identities:**
  - `tunnel-state-base`: `up`, `establishing`, `initial`, `discovering`, `requesting`
  - `discovery-method-base`: `by-amt-solicit`, `by-dns-reverse-ip`

## 3. Subtree Architecture

### 3.1 Relay Subtree (`if-feature amt-relay`)

- `addresses/address[family]`: configures `anycast-prefix` and `local-address` per address family.
- `tunnel-limit`: maximum number of concurrent AMT tunnels served by the relay.
- `secret-key-rotation-interval`: rotation period in minutes for the relay's HMAC secret key (**RECOMMENDED** maximum: `120` minutes).
- `relay-dns-resource-records/record[source-address]`: DRIAD DNS RR parameters (`precedence`, `d-bit`, `relay-type` where `0`=empty, `1`=ipv4, `2`=ipv6, `3`=domain-name, `discovery-address`, `domain-name`).
- Operational state (read-only):
  - `tunnels/tunnel[gateway-address gateway-port]` -- uses a custom IP-only tunnel key structure rather than RFC 9984 `udp-client`.
  - `multicast-flows` -- active multicast group/source flows forwarded through AMT tunnels.
  - `relay-message-statistics` -- received, sent, and error counters for AMT control messages.

### 3.2 Gateway Subtree (`if-feature amt-gateway`)

- `pseudo-interfaces/interface[name]`:
  - Configuration: `discovery-method`, `relay-discovery-address`, `relay-address`, `relay-port`, `upstream-interface`, discovery/request timeouts, retransmission counts, and destination-unreachable retry counts.
  - Operational state: `tunnel-state` (derived from `tunnel-state-base`) and per-interface traffic/control counters.
- `gateway-message-statistics`: aggregate gateway control message counters.

## 4. Operational Validation Rules

- **Address-Family Consistency:** Every configured Relay `addresses/address[family]` entry (`family`, `anycast-prefix`, `local-address`) and every Gateway `pseudo-interfaces/interface` entry (`relay-discovery-address`, `relay-address`, `local-address`) **MUST** use a consistent IP address family (all IPv4 or all IPv6).
- **Rejection Behavior:** If an operator submits an address-family-inconsistent configuration, the device **MUST** log an error or raise an alarm and **MUST** reject the inconsistent configuration.

## 5. Security and IANA Considerations

- **Transport and Access Control:** Access to the `ietf-amt` datastore **MUST** be protected via NETCONF or RESTCONF over authenticated, encrypted transports (SSH, TLS 1.3, or QUIC with mutual authentication) and governed by NACM (RFC 8341).
- **Sensitive Nodes:** Write access to `secret-key-rotation-interval` (and relay address/limit knobs) **MUST** be restricted and audited/logged, because extending the rotation interval weakens replay protection and altering tunnel limits or addresses can disrupt multicast delivery.
- **IANA Registrations:** Registers the XML namespace `urn:ietf:params:xml:ns:yang:ietf-amt` in the IETF XML Registry and registers `ietf-amt` in the YANG Module Names Registry.

## 6. Conformance Checklist

1. Gate relay and gateway subtrees behind `amt-relay` and `amt-gateway` YANG features.
2. Enforce address-family consistency across all relay and gateway IP/prefix leaves, logging and rejecting mismatches.
3. Cap default/recommended `secret-key-rotation-interval` at 120 minutes and audit writes under NACM.
4. Represent operational relay tunnels using the model's IP-only `gateway-address` + `gateway-port` key structure.

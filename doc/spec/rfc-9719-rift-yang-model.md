# RFC 9719 -- YANG Data Model for Routing in Fat Trees (RIFT)

- **RFC**: 9719
- **Title**: YANG Data Model for Routing in Fat Trees (RIFT)
- **Authors**: Z. Zhang, Y. Wei, S. Ma, X. Liu, B. Rijsman
- **Published**: April 2025
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: IETF RIFT Working Group / Routing Area (RTG)
- **DOI**: https://doi.org/10.17487/RFC9719
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9719/
- **Related Specifications**: RFC 9692 (RIFT Base), RFC 7950 (YANG 1.1), RFC 8342 (NMDA), RFC 8349 (Routing Management YANG), RFC 8343 (Interfaces YANG), RFC 8294 (Common Routing Types), RFC 8177 (Key Chain YANG), RFC 8505 (6LoWPAN Registration), RFC 8341 (NACM)

## 1. Purpose and Scope

RFC 9719 defines an NMDA-compliant (RFC 8342) YANG 1.1 (RFC 7950) data model (`ietf-rift@2025-04-04.yang`) for configuring and managing devices running Routing in Fat Trees (RIFT, RFC 9692). The module augments the IETF core routing model at `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol` (RFC 8349) under protocol identity `rift:rift`, providing configuration, operational state, statistics, TIE database inspection, RPC actions, and error notifications.

## 2. Module Identity, Imports, Features, and Typedefs

- **Module Name**: `ietf-rift` (revision `2025-04-04`)
- **Namespace**: `urn:ietf:params:xml:ns:yang:ietf-rift`
- **Prefix**: `rift`
- **Imported Modules**:
  - `ietf-inet-types` and `ietf-yang-types` (RFC 6991)
  - `ietf-routing` (RFC 8349)
  - `ietf-interfaces` (RFC 8343)
  - `ietf-routing-types` and `iana-routing-types` (RFC 8294)
  - `ietf-key-chain` (RFC 8177)
- **Optional Features**:
  - `nonce-delta-adjust`: Enables configuring nonce-delta validation window (`uint8`, range `1..5`).
  - `label-switching`: Enables RIFT MPLS label-switching extensions.
  - `tie-security`: Enables Topology Information Element (TIE) origin/outer cryptographic security configuration.
  - `link-security`: Enables Link Information Element (LIE) and link-level cryptographic security configuration.
- **Key Typedefs**:
  - `system-id`: 64-bit RIFT system identifier formatted as four dot-separated 4-hex-digit groups (`[0-9A-Fa-f]{4}(\.[0-9A-Fa-f]{4}){3}`).
  - `level`: Node level in the Clos/fat-tree topology (`uint8`, range `0..24`, default `0` for leaf).
  - `ieee802-1as-timestamp`: 64-bit unsigned integer (`uint64`) timestamp in seconds.

## 3. Data Tree Structure

The `ietf-rift` container under `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol` is organized into five functional areas:

### 3.1 Global Configuration and State (`global`)

- Node identity (`system-id`), configured vs. derived `level`, `pod`, and hierarchy indicators (ToF / leaf / leaf-only / top-of-fabric flags).
- Multicast and UDP transport defaults:
  - `rx-lie-multicast-addr`: IPv4 default `224.0.0.121`, IPv6 default `ff02::a1f7`.
  - `lie-tx-port`: Default UDP port `914`.
  - `hop-limit`: `1` or `255` (default `1`).
- Routing behavior: `algorithm-type` (`spf` or `all-path`), `overload` (`on-startup` or `immediate`), holddown/flooding timers, and global key-chain references when `tie-security` or `link-security` features are supported.

### 3.2 Interfaces and Neighbors (`interfaces`)

- Per-interface configuration referencing `if:interface-ref`:
  - `rx-flood-port`: Default UDP port `915`.
  - `holdtime`: Default `3` seconds.
  - `security-checking`: `no-checking`, `permissive`, `loose`, or `strict`.
  - Link-level address family enablement, cost, and BFD/link-security parameters.
- Operational `neighbors` list per interface tracking neighbor `system-id`, `level`, `pod`, remote link ID, flood port, and LIE Finite State Machine (FSM) state (`one-way`, `two-way`, `three-way`, `multiple-neighbors-wait`).

### 3.3 Statistics (`statistics`)

- `global`: Node-wide counters for adjacency transitions, TIE origination, and protocol errors.
- `spf-statistics`: Separate North-SPF (`n-spf`) and South-SPF (`s-spf`) run counts, execution durations, and trigger reasons.
- `interfaces` and `neighbors`: Per-interface and per-neighbor packet counters for LIE, TIE, TIDE (Topology Information Description Element), and TIRE (Topology Information Request Element) exchanges, including drops and security failures.

### 3.4 TIE Database (`database`)

- `ties` list keyed by `(tie-direction-type, originator, tie-type, tie-number)`:
  - `node`: Node TIE carrying level, capabilities, overload flag, and neighbor link descriptors.
  - `prefixes`: Prefix TIE carrying IPv4/IPv6 reachability, metric, tags, `monotonic-clock`, and RFC 8505 `transaction-id` for mobility/disaggregation.
  - `key-value`: Key-Value TIE carrying opaque operational/telemetry metadata.

### 3.5 Notifications and RPC Actions

- **Notification `error-set`**: Reports `tie-level-error` (mismatched level in received TIE) and `neighbor-error` (adjacency or protocol anomaly) with affected interface/neighbor context.
- **Actions**:
  - `clear-neighbor`: Reset a specific neighbor adjacency.
  - `clear-all-neighbors`: Reset all RIFT neighbor adjacencies on the instance.
  - `clear-spf-statistics`: Reset North/South SPF counters.
  - `clear-intf-statistics`: Reset per-interface RIFT packet counters.
  - `clear-nbr-statistics`: Reset per-neighbor TIE/TIDE/TIRE counters.

## 4. IANA and Security Considerations

- **IANA Registrations**:
  - XML Registry URI: `urn:ietf:params:xml:ns:yang:ietf-rift`.
  - YANG Module Names Registry: `ietf-rift` (`ietf-rift@2025-04-04.yang`).
- **Security**:
  - Access MUST be protected over secure management transports: NETCONF over SSH (RFC 6242) or RESTCONF over TLS 1.3 (RFC 8446).
  - Fine-grained authorization MUST be enforced via NACM (RFC 8341). Sensitive write nodes include global security modes, key-chain bindings, level/overload overrides, and destructive `clear-*` actions; readable TIE database and neighbor tables reveal internal Clos fabric topology and addressing.

## 5. Implementation and Interoperability Checklist

1. Validate `system-id` against the 64-bit dotted-hex pattern and enforce `level` bounds (`0..24`).
2. Default LIE multicast addresses (`224.0.0.121`, `ff02::a1f7`), LIE port (`914`), flood port (`915`), hop-limit (`1`), and holdtime (`3s`) consistently with RFC 9692.
3. Advertise only supported `feature` flags (`nonce-delta-adjust`, `label-switching`, `tie-security`, `link-security`) in YANG library (`ietf-yang-library`).
4. Separate `<intended>` configuration from `<operational>` derived levels, FSM states, and live TIE database entries per NMDA (RFC 8342).
5. Enforce NACM write restrictions on `security-checking`, key-chain references, and `clear-*` RPC actions.

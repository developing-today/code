# RFC 9984: YANG Groupings for UDP Clients and UDP Servers

- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** NETCONF / OPS
- **Published:** June 2026
- **Authors:** A. Huang-Feng (INSA-Lyon), P. Francois (INSA-Lyon), K. Watsen (Watsen Networks)
- **DOI:** 10.17487/RFC9984
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9984/

## 1. Overview and Scope

RFC 9984 defines two reusable, NMDA-compliant (RFC 8342) YANG 1.1 modules providing standard configuration groupings for UDP clients and UDP servers:

1. `ietf-udp-client@2026-06-15.yang`
2. `ietf-udp-server@2026-06-15.yang`

Both modules import `ietf-inet-types` (RFC 9911) and define no standalone protocol-accessible data nodes, `config false` nodes, RPCs, or notifications. Higher-layer YANG modules (such as UDP-based telemetry, syslog, or transport protocols) consume these groupings via `uses` and refine port defaults or mandatory constraints as appropriate.

## 2. Module 1: `ietf-udp-client` (Section 2)

- **Module Name:** `ietf-udp-client`
- **Revision:** `2026-06-15`
- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-udp-client`
- **Prefix:** `udpc`
- **Feature:** `local-binding` (enables explicit local IP address and local port binding for outgoing UDP packets)

### 2.1 Grouping `udp-client`

| Leaf             | Type               | Constraints / Feature                     | Semantics                                                                                                  |
| ---------------- | ------------------ | ----------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `remote-address` | `inet:host`        | `mandatory true`                          | Destination IPv4 address, IPv6 address, or hostname                                                        |
| `remote-port`    | `inet:port-number` | Optional                                  | Destination UDP port; consuming modules SHOULD refine with `default` (well-known port) or `mandatory true` |
| `local-address`  | `inet:ip-address`  | `if-feature local-binding`                | Local IPv4, IPv6, or wildcard (`0.0.0.0` / `::`); SHOULD match remote address family in normal operation   |
| `local-port`     | `inet:port-number` | `if-feature local-binding`, `default "0"` | Local UDP source port; `"0"` delegates ephemeral port assignment to the OS                                 |

## 3. Module 2: `ietf-udp-server` (Section 3)

- **Module Name:** `ietf-udp-server`
- **Revision:** `2026-06-15`
- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-udp-server`
- **Prefix:** `udps`

### 3.1 Grouping `udp-server`

Contains `list local-bind` (`key "local-address"`, `min-elements 1`) to support binding one or more local endpoints (for example, dual-stack IPv4 and IPv6 addresses or multiple interface addresses):

| Leaf (in `local-bind`) | Type               | Constraints    | Semantics                                                                                                |
| ---------------------- | ------------------ | -------------- | -------------------------------------------------------------------------------------------------------- |
| `local-address`        | `inet:ip-address`  | Key, mandatory | Local IPv4, IPv6, or wildcard (`0.0.0.0` / `::`) bind address                                            |
| `local-port`           | `inet:port-number` | Optional       | Listening UDP port; consuming modules SHOULD refine with `default` (well-known port) or `mandatory true` |

## 4. NMDA Compliance and Design Guidelines (Section 1.2)

- Both modules conform to the Network Management Datastore Architecture (RFC 8342).
- Neither module defines `config false` state nodes; operational bindings are exposed via the NMDA `<operational>` datastore when instantiated by consuming modules.
- Consuming modules are expected to refine `remote-port` (client) and `local-port` (server) with either a protocol-specific `default` or `mandatory true` so endpoints are unambiguously specified.

## 5. IANA Considerations (Section 5)

RFC 9984 registers:

1. **IETF XML Registry:**
   - `urn:ietf:params:xml:ns:yang:ietf-udp-client`
   - `urn:ietf:params:xml:ns:yang:ietf-udp-server`
2. **YANG Module Names Registry:**
   - `ietf-udp-client` (prefix `udpc`, revision `2026-06-15`)
   - `ietf-udp-server` (prefix `udps`, revision `2026-06-15`)

## 6. Security Considerations (Section 4)

- Because `ietf-udp-client` and `ietf-udp-server` only define groupings and expose no protocol-accessible nodes directly, they have no standalone attack surface.
- Consuming modules instantiating these groupings MUST document security and privacy considerations under NETCONF/RESTCONF and NACM (RFC 8341):
  - Unauthorized writes to `remote-address` / `remote-port` can redirect UDP traffic or cause data exfiltration/amplification.
  - Unauthorized writes to `local-bind` (`local-address` / `local-port`) can disrupt service availability or bind unintended interfaces.
  - Unauthorized reads of configured addresses and ports may reveal internal network topology and active services.

## 7. Implementation Checklist

- [ ] Vendor `ietf-udp-client@2026-06-15.yang` and `ietf-udp-server@2026-06-15.yang` alongside `ietf-inet-types` (RFC 9911).
- [ ] Advertise `local-binding` feature on `ietf-udp-client` only when the host stack supports explicit UDP source address/port binding.
- [ ] Refine `remote-port` and `local-port` with `default` or `mandatory true` in every consuming YANG module.
- [ ] Validate address-family alignment between `local-address` and resolved `remote-address` on UDP client sockets.
- [ ] Handle wildcard bindings (`0.0.0.0`, `::`) and OS-assigned ephemeral ports (`local-port = 0`) cleanly in `<operational>` state reporting.

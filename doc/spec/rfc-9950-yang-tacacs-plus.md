# RFC 9950: A YANG Data Model for Terminal Access Controller Access-Control System Plus (TACACS+)

- **RFC:** 9950
- **Title:** A YANG Data Model for Terminal Access Controller Access-Control System Plus (TACACS+)
- **Status:** Proposed Standard (IETF Standards Track)
- **Stream / Area / Working Group:** IETF / Operations and Management Area (OPS) / OPSAWG
- **Published:** March 2026
- **Authors:** M. Boucadair, Ed. (Orange), B. Wu (Huawei Technologies)
- **Obsoletes:** RFC 9105
- **DOI:** `10.17487/RFC9950`
- **Source:** https://www.rfc-editor.org/info/rfc9950/

## 1. Purpose and Changes Since RFC 9105

RFC 9950 defines the NMDA-compliant (RFC 8342) YANG 1.1 module `ietf-system-tacacs-plus` (revision `2026-03-31`, namespace `urn:ietf:params:xml:ns:yang:ietf-system-tacacs-plus`, prefix `sys-tcs-plus`), augmenting `/sys:system` in RFC 7317 to configure TACACS+ clients for centralized AAA. It obsoletes RFC 9105 primarily by adding full **TACACS+ over TLS 1.3** support per RFC 9887.

Key changes from RFC 9105 (Section 1.1):

- Adds TLS 1.3 transport configuration (`choice security` -> `case tls`), global reusable `client-credentials` and `server-credentials` lists gated by `feature credential-reference`, `domain-name`, and `sni-enabled` (with a `must '../domain-name'` constraint).
- Enforces `unique "address port"` on the `server` list and removes the fixed default port on `port` (now mandatory; default legacy port is `49`, TACACS+ over TLS default port is `300`).
- Fixes the `must` constraint under `tacacs-plus` requiring at least one server with the `authentication` bit when `sys-tcs-plus:tacacs-plus` is in `user-authentication-order`.
- Adds a VRF consistency constraint tying `vrf-instance` to `source-interface`'s bound network instance (`ni:bind-ni-name`).
- Adds TLS operational counters (`discontinuity-time`, `cert-errors`, and feature-gated `rpk-errors`) under `statistics`.

## 2. Core YANG Data Model Structure (Sections 3-4)

| Node / Grouping                                         | Path / Scope                                            | Key Semantics                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------- | ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tacacs-plus`                                           | `augment /sys:system`                                   | Root container for TACACS+ client configuration and telemetry.                                                                                                                                                                                                                      |
| `client-credentials* [id]` / `server-credentials* [id]` | Under `tacacs-plus` (`if-feature credential-reference`) | Globally provisioned TLS credentials (`nacm:default-deny-write`), referenced via `client-credentials-ref` / `server-credentials-ref`.                                                                                                                                               |
| `server* [name]`                                        | `unique "address port"`, `ordered-by user`              | Redundant AAA servers with `server-type` bits (`authentication`, `authorization`, `accounting`), `domain-name`, `sni-enabled`, `address`, `port`, `single-connection`, `timeout` (default `5` s), `source-ip`/`source-interface`, and `vrf-instance`.                               |
| `choice security`                                       | Mandatory under `server`                                | `case tls` (TLS 1.3 only: `must` rejects `tlscmn:tls12` for both `min` and `max`; supports X.509 certificates, raw public keys, and TLS 1.3 EPSKs via RFC 9640/9641/9642/9645) or deprecated `case obfuscation` (`shared-secret`, `nacm:default-deny-all`, recommended >=32 chars). |
| `statistics` (`config false`)                           | Under `server`                                          | `discontinuity-time`, `connection-opens/closes/aborts/failures/timeouts`, `messages-sent/received`, `errors-received`, `sessions`, `cert-errors`, `rpk-errors`.                                                                                                                     |

## 3. Security and IANA Considerations (Sections 6-7)

- **Management transport and NACM (Section 6):** Accessed via NETCONF (RFC 6241) or RESTCONF (RFC 8040) over secure mutually authenticated transport (SSH, TLS, or QUIC). `shared-secret` carries `nacm:default-deny-all`; `client-credentials` and `server-credentials` carry `nacm:default-deny-write`.
- **IANA (Section 7):** Registers namespace URI `urn:ietf:params:xml:ns:yang:ietf-system-tacacs-plus` in the IETF XML Registry and module `ietf-system-tacacs-plus` (prefix `sys-tcs-plus`) in the YANG Module Names registry.

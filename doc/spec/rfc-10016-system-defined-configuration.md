# RFC 10016: System-Defined Configuration

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10016/
- **RFC Number**: 10016
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: NETMOD (Network Modeling) / OPS (Operations and Management)
- **Publication Date**: September 2026
- **DOI**: 10.17487/RFC10016
- **Authors**: Q. Ma (Ed., Huawei), Q. Wu (Huawei), C. Feng
- **Updates**: RFC 8342 (Network Management Datastore Architecture, NMDA)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Updates to RFC 8342

RFC 10016 updates the Network Management Datastore Architecture (NMDA, RFC 8342) by defining a read-only conventional configuration datastore named
`<system>` that exposes device-supplied (`config true`) configuration
regardless of whether it is currently in use in `<operational>`.

Key updates to RFC 8342 (Section 1.3):

1. **Conventional Configuration Datastore**: Redefines the set to
   `<running>`, `<startup>`, `<candidate>`, `<system>`, and `<intended>`.
2. **Merge Semantics into `<intended>`**: Configuration in `<running>` is
   merged with `<system>` to form `<intended>`, with `<running>` taking
   precedence over matching nodes in `<system>`. If either datastore requires
   configuration transformations (such as template expansion or removal of
   inactive nodes), transformations MUST be performed independently on each
   datastore before merging (Section 4).
3. **Origin Annotation (`ietf-origin`)**: Updates the `"intended"` origin
   identity (RFC 8342 Section 5.3.4) so `"intended"` applies strictly to
   configuration explicitly originating from `<running>` (including nodes
   copied from `<system>` into `<running>`). Nodes present in `<system>` and
   not configured or overridden in `<running>` MUST be reported with origin
   `"system"` in `<operational>`.

## 2. Kinds of System Configuration (Section 2)

| Kind                  | Lifecycle                                                                                            | Examples                                                       |
| --------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Always Present        | Generated in `<system>` at device power-on regardless of hardware or feature state.                  | Always-existing loopback interface (`lo0`).                    |
| Conditionally Present | Added to or removed from `<system>` dynamically as hardware, licenses, or features appear/disappear. | Interface card insertion/removal; licensed subsystem defaults. |

`<system>` does not persist across reboots and contains only `config true`
nodes (`config false` nodes are out of scope).

## 3. Datastore Operations and Dynamic Behaviors (Sections 3-6)

- **Read-Only to Clients**: Direct protocol edits or deletions against
  `<system>` MUST be denied.
- **Immediate Validation**: Whenever `<system>` changes (for example, via
  hardware events, license changes, or software upgrades), the server MUST
  immediately update and validate `<intended>`. Updates MAY be observed via
  YANG Push / on-change notifications (RFC 8639, RFC 8641).
- **Referencing**: Client configuration in `<running>` may reference
  `<system>` nodes (targets of `leafref`, `instance-identifier`, `when`/`must`
  XPath expressions, `mandatory true`, or `min-elements`).
- **Overriding & Descendants**: Clients may override permitted `<system>`
  leaf values or add descendant nodes by writing them in `<running>`. If an
  override in `<running>` is later deleted, the `<system>` value reappears in
  `<intended>`.
- **Missing Resources**: If a hardware resource disappears from `<system>`,
  pre-provisioned configuration may remain in `<running>` and `<intended>`
  without appearing in `<operational>`.

## 4. `ietf-system-datastore` YANG Module (Section 7)

- **Module Name**: `ietf-system-datastore` (revision `2026-09-16`)
- **Namespace**: `urn:ietf:params:xml:ns:yang:ietf-system-datastore`
- **Prefix**: `sysds`
- **Identity**: `identity system { base ds:conventional; }` (imports
  `ietf-datastores` from RFC 8342)
- **NETCONF Access**: `<get-data>` RPC with `<datastore>sysds:system</datastore>`
- **RESTCONF Access**: `GET {+restconf}/ds/ietf-system-datastore:system/...`
- **Compliance**: Conforming NMDA servers MUST implement `<system>` and
  `ietf-system-datastore`, and SHOULD implement `<intended>`.

## 5. Security and IANA Considerations (Sections 8 and 10)

- **Transport & Access Control**: Management protocols (NETCONF/RESTCONF)
  must use mutually authenticated secure transport (SSH, TLS 1.3, or QUIC)
  and enforce NACM (RFC 8341).
- **Sensitive System Nodes**: Read access to sensitive nodes (hardware IDs,
  security policies, critical resources) MUST be access-controlled and
  audited; unauthorized `<running>` overrides that shadow sensitive `<system>`
  policies MUST be prevented.
- **IANA Registrations**:
  - IETF XML Registry (`ns`): `urn:ietf:params:xml:ns:yang:ietf-system-datastore`
  - YANG Module Names Registry: `ietf-system-datastore` (prefix `sysds`,
    Maintained by IANA: `N`, Reference: RFC 10016).

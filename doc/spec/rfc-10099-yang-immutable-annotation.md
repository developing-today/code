# RFC 10099: YANG Metadata Annotation for the Immutable Flag

- **Document:** RFC 10099 (Proposed Standard, December 2026; updates RFC 8040 and RFC 8526)
- **Authors:** Q. Ma (Ed.), Q. Wu, B. Lengyel (Ed.), H. Li
- **Working Group / Area:** Network Modeling (NETMOD) / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10099/
- **DOI:** https://doi.org/10.17487/RFC10099
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10099 defines a read-only, server-provided YANG metadata annotation (`immutable`, boolean, per RFC 7952) in the YANG 1.1 module `ietf-immutable-annotation` (revision `2026-12-03`, prefix `imma`) to formally communicate when `config true` system-provided configuration nodes cannot be modified or deleted by clients. Unlike `config false`, marking system data as `config true` with `imma:immutable="true"` allows clients to configure writable child nodes beneath immutable containers/lists, reference immutable nodes via `when`/`must`/`leafref` constraints, and guarantee mandatory system list entries (such as predefined admin roles, hardware-detected interface types, or LNE-allocated interfaces).

The annotation is strictly **descriptive** (documenting existing server behavior, not prescribing it). A server MUST NOT set `immutable="true"` on non-system configuration, and servers MUST ignore any `immutable` annotations sent by clients. Attempting to modify an immutable node is expected to fail with `error-tag: invalid-value`.

## 2. Applicability and Protocol Extensions (Sections 3-4)

- **Allowed datastores:** Visible ONLY in read-only NMDA datastores: `<system>` (RFC 10016), `<intended>`, and `<operational>`, and ONLY when explicitly requested via `with-immutability`. Requesting `with-immutability` on any other datastore (such as `<running>` or `<candidate>`) MUST return an error with `error-tag: unknown-element`.
- **NETCONF extension (Section 4.2.1, updates RFC 8526 Section 3.1.1):** Augments `/ncds:get-data/ncds:input` with `leaf with-immutability { type empty; }` constrained by `when` to `sysds:system`, `ds:intended`, or `ds:operational`. Clients discover support via YANG Library (`ietf-immutable-annotation`).
- **RESTCONF extension (Section 4.2.2, updates RFC 8040 Sections 4.8 and 9.1.1):** Adds valueless GET query parameter `with-immutability` (e.g., `?with-immutability`). If supplied with any value, the server MUST return `400 Bad Request` with `error-tag: invalid-value`. Capability discovery URI: `urn:ietf:params:restconf:capability:with-immutability:1.0`.

## 3. Semantics Across YANG Statements and Inheritance (Sections 5-7)

- **Recursive inheritance (Section 6):** Top-level nodes default to `immutable="false"` if omitted. Every child node inherits its parent's immutability unless explicitly overridden by an `immutable` annotation on that descendant (with no limit on toggles down the tree). Servers may omit inherited/default annotations or emit them explicitly.
- **Read-write datastore visibility (Sections 4.1, 7):** Clients MAY explicitly configure an immutable node in `<running>`/`<candidate>` with the **exact same value** as in `<system>` and later delete it from `<running>`, but neither action alters `<intended>`.
- **Per-statement rules (Section 5):**
  - `leaf`: Cannot be overridden with a different value in `<running>` or removed from `<intended>`.
  - `container`, `anydata`, `anyxml`: Cannot be removed from `<intended>`; immutability propagates recursively to descendants.
  - `list` & `leaf-list`: Because RFC 7952 forbids attaching annotations to an entire list/leaf-list instance, only individual entries can be annotated directly; a list/leaf-list as a whole inherits immutability from its parent (blocking additions, deletions, or `ordered-by user` reordering when immutable).

## 4. NACM Ordering, Security, and IANA Considerations (Sections 8-12)

- **NACM precedence (Section 8):** Immutability checks MUST run **after** NACM (RFC 8341) authorization; unauthorized edits return `access-denied`, not `invalid-value`. Annotations are only visible to clients permitted to read the annotated nodes.
- **Transport security (Section 12):** NETCONF/RESTCONF sessions MUST use mutually authenticated secure transports (SSH, TLS 1.3 RFC 9846, or QUIC RFC 9000).
- **IANA Registrations (Section 10):**
  - XML Namespace (`ns`): `urn:ietf:params:xml:ns:yang:ietf-immutable-annotation`
  - YANG Module Names: `ietf-immutable-annotation` (`prefix: imma`, `Maintained by IANA? N`, `RFC 10099`)
  - RESTCONF Capability URNs: Index `:with-immutability` -> `urn:ietf:params:restconf:capability:with-immutability:1.0`

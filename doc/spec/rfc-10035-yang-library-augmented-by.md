# RFC 10035: YANG Library: Addition of the augmented-by List

## Metadata

- **RFC:** [RFC 10035](https://www.rfc-editor.org/info/rfc10035/)
- **Title:** YANG Library: Addition of the augmented-by List
- **Status:** Proposed Standard (IETF Standards Track, NETCONF WG / OPS Area)
- **Updates:** RFC 8525 (YANG Library)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10035`
- **Authors:** Z. Lin (Huawei), B. Claise (Everything OPS), I. D. Martinez-Casanueva (Telefonica)
- **Normative References:** RFC 3688, RFC 6020, RFC 7950 (YANG 1.1), RFC 8341 (NACM), RFC 8525 (YANG Library)

## 1. Scope and Motivation (Sections 1 - 3)

YANG (RFC 7950) defines four module dependency types: two **direct** dependencies (`import`, `include`) visible in a module's own source, and two **reverse** dependencies (`augment`, `deviation`) defined externally in other modules. RFC 8525 (`ietf-yang-library`) exposed `deviation` but omitted `augment`, forcing NETCONF/RESTCONF clients to download and parse every YANG module on a device to reconstruct the effective schema tree.

RFC 10035 updates RFC 8525 by defining the `ietf-yang-library-augmentedby` YANG module, which adds a read-only `augmented-by` leaf-list to `ietf-yang-library`. Key use cases include:

1. **Data Mesh / YANG-Push Telemetry (Section 3.1):** Allows YANG-Push receivers (especially for configured subscriptions over UDP) to resolve reverse dependencies (e.g., `ietf-ip` augmenting `ietf-interfaces`) on demand without fetching the entire server module-set.
2. **Multi-Vendor Data Catalogs (Section 3.2):** Enables metadata collectors to capture full implemented module relationships directly from YANG Library queries.

## 2. YANG Module Specification (Section 4)

- **Module Name:** `ietf-yang-library-augmentedby` (YANG 1.1, initial revision `2026-08-26`)
- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-yang-library-augmentedby`
- **Prefix:** `yanglib-aug`
- **Tree Structure (Section 4.1.1):**

```text
module: ietf-yang-library-augmentedby

  augment /yanglib:yang-library/yanglib:module-set/yanglib:module:
    +--ro augmented-by*   -> ../../yanglib:module/name
  augment /yanglib:modules-state/yanglib:module:
    x--ro augmented-by*   -> ../../yanglib:module/name
```

- **NMDA and Legacy Compatibility:** Both the NMDA path (`/yanglib:yang-library/yanglib:module-set/yanglib:module`) and the deprecated RFC 7895 path (`/yanglib:modules-state/yanglib:module`, marked `status deprecated`) are augmented in the same module.
- **Leafref Constraints:**
  - `type leafref { path "../../yanglib:module/yanglib:name"; }`
  - Both the base module and every augmenting module MUST be listed in the **same `module-set`** (otherwise YANG validation fails).
  - The same augmenting module MAY appear in `augmented-by` of multiple base modules.
  - MUST NOT (directly or indirectly) refer to the module being augmented itself, and MUST NOT reference modules in `import-only-module`. Robust clients SHOULD still handle self-reference cycles gracefully.

## 3. Direct-Augment Semantics (Section 4.2)

- **Direct Augment Only:** `augmented-by` records **only direct** augmentation relationships -- specifically, the direct parent module of the `augment` target node (RFC 7950 Section 7.17). Transitive/recursive schema-tree dependencies are out of scope for the server and MUST be computed by the client if needed.
- **Worked Examples (Section 4.2.2):**
  - _Example 1 (Fan-in):_ Module B augments `/A:foo-a` and Module C augments `/A:foo-a` -> Module A lists `augmented-by: [B, C]`.
  - _Example 2 (Chained):_ Module B augments `/A:foo-a` with `foo-b`, and Module C augments `/A:foo-a/B:foo-b` with `leaf-c` -> Module A lists `augmented-by: [B]` only; Module B lists `augmented-by: [C]`.

## 4. Operational, Security, and IANA Considerations (Sections 5 - 7)

- **Operational (Section 5):** Increases `ietf-yang-library` payload size; servers SHOULD update `augmented-by` entries whenever YANG modules are onboarded or updated.
- **Security (Section 6):** All nodes are read-only (`config false`); no RPCs or actions are defined. Access over NETCONF/RESTCONF requires secure transport (SSH, TLS 1.3 per RFC 9846, or QUIC per RFC 9000) with mutual authentication. Because `/yang-library/module-set/module/augmented-by` and `/modules-state/module/augmented-by` expose server module composition and optional features, NACM (RFC 8341) policies SHOULD restrict read access to authorized users.
- **IANA (Section 7):**
  - XML `ns` Registry: `urn:ietf:params:xml:ns:yang:ietf-yang-library-augmentedby`.
  - `YANG Module Names` Registry: `ietf-yang-library-augmentedby`, prefix `yanglib-aug`, Maintained by IANA: `N`, Reference: RFC 10035.

## 5. Implementation Checklist

- [ ] Augment both `/yanglib:yang-library/yanglib:module-set/yanglib:module` and deprecated `/yanglib:modules-state/yanglib:module` with `yanglib-aug:augmented-by`.
- [ ] Populate only **direct** augmenting modules belonging to the same `module-set`; exclude self-references and `import-only-module` entries.
- [ ] Implement client-side BFS/DFS traversal over `augmented-by` (with cycle guard) when transitive reverse dependencies are required.
- [ ] Enforce NACM read restrictions on `augmented-by` subtrees.

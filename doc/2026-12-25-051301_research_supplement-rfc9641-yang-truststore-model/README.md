# Research Supplement: RFC 9641 -- A YANG Data Model for a Truststore

- **Batch**: `21513-b664` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F877-F879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9641, *A YANG Data Model for a Truststore* (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9641/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9641 (authored by K. Watsen, October 2024) defines a YANG 1.1 (RFC 7950) data model for configuring bags of certificates and bags of raw public keys that other NETCONF/RESTCONF protocol models reference as trust anchors, building directly on `ietf-crypto-types` (RFC 9640).

Key architectural mechanisms specified in RFC 9641:

- **Inline vs. central truststore references**: Provides groupings enabling raw public keys (via `public-key-grouping` from RFC 9640) and certificates to be configured either inline within a consuming module or by reference to a central truststore instance.
- **Embeddable `truststore-grouping` (Section 2.1.3.5)**: Separates the reusable `truststore-grouping` from top-level protocol-accessible nodes so sub-systems can instantiate isolated local truststores alongside or instead of a central truststore.
- **NMDA compliance (Section 1.3)**: Adheres to the Network Management Datastore Architecture (RFC 8342), expecting factory-installed trust anchors (for example, well-known service roots) to surface in `<operational>`.
- **Certificate expiration alerts**: Emits notifications when truststore certificates approach expiration.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` peer trust-anchor bags, federation root bundles, and local-vs-global trust scopes:

1. **Scoped vs. central trust bags**: Mirroring `truststore-grouping` allows individual `pkgs/id` worlds or federation relays to declare isolated trust bags without mutating a node's global trust roots.
2. **Operational visibility of built-in roots**: Separating factory/built-in trust anchors (read-only operational state) from user-configured anchors aligns cleanly with deterministic `pkgs/id` config snapshots.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9641/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track scoped vs. central trust-bag modeling for `pkgs/id` federation anchors under `#21513`.

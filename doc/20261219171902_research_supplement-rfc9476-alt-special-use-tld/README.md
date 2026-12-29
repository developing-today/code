# Research Supplement: RFC 9476 -- The `.alt` Special-Use Top-Level Domain (E535-E537)

- **Batch**: `21513-b404` (`code-producer-seat`)
- **Track**: Track E (`E535-E537`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `1a0ef4cf9e5806a8b304f5fe70394748fee3ec82`
- **Primary Source**:
  - IETF RFC 9476 (Proposed Standard, September 2023): https://www.rfc-editor.org/info/rfc9476/

## 1. Specification Summary

**RFC 9476** (_The `.alt` Special-Use Top-Level Domain_, Standards Track, September 2023) reserves the top-level label `alt` (`.alt`, short for "alternative") in the IANA **Special-Use Domain Name** registry established by RFC 6761. Its explicit purpose is to designate names that belong to **non-DNS / alternative naming contexts** and are **not** rooted in the global IANA-administered DNS hierarchy.

## 2. Key Design Decisions and Resolver Semantics

1. **Pseudo-TLD Instead of `alt.arpa`**: RFC 9476 deliberately reserves `.alt` as a top-level pseudo-TLD rather than a subdomain under `.arpa` (such as `alt.arpa`). Using a top-level label ensures that if an alternative-namespace name leaks into a standard DNS stub or recursive resolver, it does not trigger parent-zone resolution in the global DNS (addressing operational leakage concerns discussed in RFC 8244).
2. **Non-DNS Signaling**: Names ending in `.alt` signal to applications, users, and DNS software that the name is intended for resolution by a non-DNS mechanism rather than the global DNS root.
3. **DNS Resolver Behavior**: Because `.alt` is reserved as a special-use domain name not delegated in the global DNS, standard DNS resolvers should not expect global DNS delegation for `.alt` and should avoid forwarding leaked `.alt` queries upstream as ordinary public domain lookups.
4. **No Sub-Namespace Governance by IETF**: RFC 9476 reserves the `.alt` suffix without establishing a centralized IANA sub-registry beneath `.alt`; alternative naming systems using `.alt` are responsible for their own collision-avoidance conventions.

## 3. Relevance to `developing-today/code`

- **Namespace Isolation**: When local-first, peer-to-peer, or content-addressed identifiers are represented using hostname-like syntax, placing non-DNS names under `.alt` avoids colliding with future ICANN gTLD delegations and prevents accidental public DNS leakage.
- **Resolver and URL Validation**: Network clients, link parsers, and test fixtures should recognize `.alt` as a reserved non-DNS namespace rather than treating it as a resolvable public TLD or failing validation with ad-hoc `.local`/`.internal` assumptions.

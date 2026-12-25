# Research Supplement: RFC 9650 -- Revision to Registration Procedures for IS-IS Neighbor Link-Attribute Bit Values

- **Track / Cells**: Track D (`D883-D885`)
- **Batch**: `21513-b668` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: T. Li, *Revision to Registration Procedures for IS-IS Neighbor Link-Attribute Bit Values*, IETF RFC 9650, Proposed Standard, August 2024, https://www.rfc-editor.org/info/rfc9650/ (DOI: `10.17487/RFC9650`, updates RFC 5029)

## 1. Summary of Primary Source

RFC 5029 (*Definition of an IS-IS Link Attribute Sub-TLV*, September 2007) defined the IANA registry **IS-IS Neighbor Link-Attribute Bit Values** under a **Standards Action** registration policy. In operational practice, requiring full Standards Action prevented allocation of bit positions to experimental protocol extensions and raised the risk of **code point squatting** (deployments picking unregistered bit positions that later collide with standardized allocations).

RFC 9650 (Link State Routing Working Group, Routing Area) updates RFC 5029 by changing the registration procedure for the **IS-IS Neighbor Link-Attribute Bit Values** registry from **Standards Action** to **Expert Review** per BCP 26 (RFC 8126). Designated experts follow the general IS-IS codepoint guidance in RFC 7370 alongside the specific link-attribute guidance in RFC 5029. Security considerations remain governed by RFC 5029.

## 2. Design Takeaways for `developing-today/code`

1. **Registry Governance Prevents Bit-Space Squatting**: Overly rigid allocation policies on compact capability/attribute bitfields drive ad-hoc bit squatting in experimental plugins and forks. Separating stable standards-track bits from an Expert Review allocation tier lets experimental extensions claim non-colliding identifiers early.
2. **Explicit Designated-Review Checklists**: RFC 9650 pairs the lighter Expert Review threshold with explicit reviewer criteria (RFC 7370 + RFC 5029). Internal bitflag and capability registries in `pkgs/id` (e.g., envelope feature flags, peer capability bitmasks, and link-attribute TLV extensions) benefit from a documented review rubric covering bit exhaustion, wire compatibility, and deprecation semantics.
3. **Separation of Governance Updates from Wire-Format Changes**: RFC 9650 modifies registry policy cleanly without altering on-the-wire encoding or security properties, illustrating how protocol evolution can decouple allocation governance from parser changes.

## 3. Verification & Caveats

- Producer-authored docs-only research supplement (`compiled_by_producer: false`).
- Landing verification: confirm Markdown renders cleanly, all URLs resolve, and `git diff --check` passes with no stray whitespace or non-ASCII characters.

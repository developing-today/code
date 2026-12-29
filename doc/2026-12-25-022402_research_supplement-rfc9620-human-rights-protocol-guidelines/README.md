# Research Supplement: RFC 9620 -- Guidelines for Human Rights Protocol and Architecture Considerations

- **Batch**: `21513-b659` (`code-producer-seat`)
- **Track / Cells**: Track E (`E871-E873`)
- **Primary Source**: IRTF RFC 9620, _Guidelines for Human Rights Protocol and Architecture Considerations_ (G. Grover, N. ten Oever, HRPC RG, Informational, September 2024) -- https://www.rfc-editor.org/info/rfc9620/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9620 updates the human rights protocol considerations framework originally published in RFC 8280. Produced by the IRTF Human Rights Protocol Considerations (HRPC) Research Group, it provides concrete architectural questions and review criteria so protocol designers can evaluate how identifier design, traffic visibility, censorship choke points, error reporting, and internationalization affect privacy, freedom of expression, freedom of assembly and association, non-discrimination, and security.

## 2. Core Review Dimensions

1. **Identifier Correlation and Privacy Hygiene**:
   - Protocols rely on identifiers (such as IP addresses or QUIC connection identifiers) to correlate packets across time and space.
   - Because persistent identifiers enable cross-session tracking and chill free expression, protocol designs should minimize linkability, limit passive network-operator inspection, and adopt privacy-preserving identifier rotation practices (referencing RFC 6973).
2. **Censorship Resistance and Transparent Restriction Signaling**:
   - Architects should audit whether a protocol introduces centralized choke points or exposes cleartext identifiers that facilitate selective blocking.
   - Where access restrictions can occur, protocols should define distinct, unambiguous error codes separating administrative policy blocks from legal unavailability so end users can tell why a resource is restricted.
3. **Multilingual Access and Language Tagging**:
   - Labeling user-facing protocol metadata with explicit language identifiers enables content to be presented and accessed across multiple languages, supporting non-discrimination and participation in cultural and scientific life.

## 3. Relevance to `developing-today/code`

- **Decentralized Identity & Sync Protocols (`id-sync`, `id-caps`)**: Peer discovery, relay announcements, and capability tokens should minimize long-lived linkable metadata on the wire and avoid mandatory single-operator choke points.
- **Explicit Failure Taxonomy**: Protocol error codes in hosted workers and federation gateways should clearly distinguish policy/administrative rejections from transient transport or legal blocks without leaking sensitive internals.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9620/
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.

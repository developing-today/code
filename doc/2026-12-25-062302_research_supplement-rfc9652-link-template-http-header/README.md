# Research Supplement: IETF RFC 9652 - The Link-Template HTTP Header Field

- **Track / Cells**: Track F (`F880-F882`)
- **Batch**: `21513-b666` (`offset-producer-seat`)
- **Primary Source**: IETF RFC 9652, _The Link-Template HTTP Header Field_ (September 2024, Standards Track), https://www.rfc-editor.org/info/rfc9652/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9652 defines the `Link-Template` HTTP header field, complementing the `Link` header (RFC 8288) by conveying parameterized URI Templates (RFC 6570) rather than concrete, pre-expanded URIs. Built directly on HTTP Structured Field Values (RFC 9651), `Link-Template` uses a Structured `List` of `String` items carrying URI Templates with typed parameters (`rel`, `anchor`, `var-base`, `title`, and `Display String` values) so HTTP API clients can construct related resource URLs without hard-coding server path conventions.

## 2. Core Protocol & Syntax Mechanisms

1. **Structured Field Encoding (RFC 9651)**:
   - `Link-Template` is defined as a Structured Field `List` whose members are `String` items containing URI Templates (RFC 6570).
   - Member parameters carry link relation types (`rel`), optional context overrides (`anchor`), variable vocabulary prefixes (`var-base`), and internationalized titles via Structured Field `Display String` (`%"..."`).
2. **Complementary Role to `Link` (RFC 8288)**:
   - Whereas `Link` enumerates fixed target URIs, `Link-Template` describes families of related resources (for example paginated collections, item lookup endpoints, or filtered views) in a single compact header.
3. **Deterministic Parsing & Fail-Closed Handling**:
   - Because it inherits RFC 9651 parsing rules, malformed structured syntax causes deterministic parse failure rather than ambiguous ad-hoc regex splitting, and unknown parameters are ignored cleanly unless explicitly constrained.

## 3. Design Implications for `developing-today/code`

- **Self-Describing Hosted APIs**: Hosted worker routes and web shell APIs can advertise parameterized discovery endpoints (such as `/blobs/{hash}`, `/docs/{id}`, or `/logs?cursor={cursor}`) via `Link-Template` headers, reducing client-side URL path coupling.
- **Strict Header Validation**: Parsing `Link-Template` with an RFC 9651 Structured Fields parser ensures uniform handling of quoted strings, lowercase parameter keys, and percent-encoded `Display String` titles across Rust and TypeScript edges.
- **Variable Vocabulary Alignment**: Pairing `var-base` with documented contract field names keeps API template variables aligned with living specs and enables mechanical conformance testing of advertised templates.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9652/`), and claims match RFC 9652.

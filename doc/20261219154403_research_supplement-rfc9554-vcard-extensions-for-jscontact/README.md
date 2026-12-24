# Research Supplement: RFC 9554 -- vCard Format Extensions for JSContact

- **Batch**: `21513-b401` (Track C, cells `C532-C534`)
- **Primary Sources**:
  - R. Stepanek and M. Loffredo, "vCard Format Extensions for JSContact," RFC 9554, Proposed Standard, May 2024 (updates RFC 6350): <https://www.rfc-editor.org/info/rfc9554/>
  - Companion conversion spec (RFC 9555): <https://www.rfc-editor.org/info/rfc9555/>

## 1. Semantic Alignment Between vCard (RFC 6350) and JSContact (RFC 9553)

JSContact (RFC 9553) defines a modern JSON contact representation that introduces richer semantics than vCard 4.0 (RFC 6350) rather than acting as a literal 1-to-1 wrapper like jCard. RFC 9554 updates RFC 6350 with new vCard properties, parameters, and component definitions so contact data can round-trip between vCard and JSContact under RFC 9555 without semantic loss, while remaining standalone-useful inside vCard.

## 2. Key Extensions Used in Conversion

- **Note Attribution Parameters**: Defines `AUTHOR` (Section 4.1, mapping to the JSContact `Note` author's `uri`) and `AUTHOR-NAME` (Section 4.2, mapping to the `Note` author's `name`) on vCard `NOTE` properties.
- **Structured Address Components**: Extends vCard `ADR` components (such as `subdistrict`) to align with JSContact structured address fields.
- **Grammar Reuse**: ABNF syntax definitions build directly on RFC 5234 and RFC 6350 base rules, with language tags following RFC 5646 (BCP 47) and URIs following RFC 3986.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9554 and RFC 9555 URLs resolve.

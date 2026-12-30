# RFC 5784: Sieve Email Filtering -- Sieves and Display Directives in XML

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b552` / Track C (`C733-C735`)
- **Primary Sources**:
  - [RFC 5784 -- Sieve Email Filtering: Sieves and Display Directives in XML](https://www.rfc-editor.org/info/rfc5784/)
  - [IETF Sieve Working Group Documents](https://datatracker.ietf.org/wg/sieve/documents/)
  - [IETF Sieve Working Group Charter & Milestones](https://datatracker.ietf.org/wg/sieve/about/)

## 1. Purpose and Relation to RFC 5228

RFC 5784 (Standards Track, March 2010, N. Freed and S. Vedam) specifies a lossless XML representation for Sieve email filtering scripts defined by RFC 5228 and its extensions (such as Variables per RFC 5229, Environment per RFC 5183, and MIME Part Tests per RFC 5703). Its primary goal is to enable structured authoring tools, webmail UIs, and XML transformation pipelines (XSLT) to parse, display, edit, and serialize Sieve scripts without losing editor metadata or comments.

## 2. Core XML Representation Rules

- **Command and Test Structure**: Sieve controls, actions, and tests map to XML elements whose arguments are represented as child elements (`str`, `num`, `tag`). Unlike commands, tests cannot be followed by a command block.
- **Argument Value Encoding**: The literal string, numeric value, or tag identifier appears as character data inside its element, with no defined attributes on those argument elements.
- **Whitespace Preservation**: Processors MUST preserve all whitespace inside `str` element body content so string literals round-trip identically into Sieve syntax.

## 3. Display Directives and Round-Trip Comment Encoding

To let graphical editors store presentation hints and foreign-namespace annotations inside standard Sieve scripts without altering execution semantics, RFC 5784 defines two display elements and a deterministic comment encoding:

- `displayblock`: Encloses any number of Sieve statements at any nesting level, accepts arbitrary attributes, and is semantically meaningless to Sieve script evaluation.
- `displaydata`: Carries editor-specific display metadata (for example, human-readable rule descriptions) that editors MAY preserve across editing sessions.
- **Bracketed Comment Serialization**:
  1. Foreign-namespace XML content is serialized inside Sieve bracketed comments delimited by `/* [/` and `/] */`.
  2. `displaydata` content is serialized inside Sieve bracketed comments delimited by `/* [|` and `|] */`.
- **Forbidden Delimiter Sequence**: Editors SHALL NOT include `*/` inside `displayblock`, `displaydata`, or foreign markup, because escaping it would complicate processors; processors MAY reject documents containing `*/` in those contexts as invalid.

## 4. Schema Validation and Security Considerations

- **Optional Validation**: RFC 5784 Appendix B provides an informative XML Schema using lax validation rules for foreign-namespace elements inside complex content models. Processors MAY validate against a schema and reject non-conforming documents.
- **Security Posture**: All Sieve and extension security considerations apply directly to the XML representation, alongside XML-specific parsing risks referenced in RFC 3470 Section 7 (such as entity expansion or external DTD resolution).

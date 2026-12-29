# RFC 9264: Linkset Media Types (`application/linkset` and `application/linkset+json`)

- **Track / Matrix Cells**: Track C (`C361`-`C363`)
- **Batch**: `21513-b273` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9264: Linkset: Media Types and a Link Relation Type for Link Sets](https://www.rfc-editor.org/info/rfc9264/)
  - [RFC 9727: api-catalog Well-Known URI (adopting RFC 9264 Section 4.2)](https://www.rfc-editor.org/info/rfc9727/)

## 1. Motivation and Media Types

When a resource needs to publish dozens or hundreds of typed web links (RFC 8288), embedding them directly inside HTTP `Link` response headers hits header-size limits and bloats every request. RFC 9264 (published July 2022) solves this by defining standalone representations for sets of links ("link sets") alongside the `linkset` link relation type so HTTP responses can point to an external linkset document.

| Media Type                 | Format                                                                   | Primary Use                                                                                                  |
| -------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| `application/linkset`      | Text format mirroring RFC 8288 HTTP `Link` header field-value syntax.    | Lightweight line-oriented serialization and direct compatibility with existing `Link` header parsers.        |
| `application/linkset+json` | Structured JSON representation (Section 4.2) with JSON-LD compatibility. | Machine-readable API catalogs (such as RFC 9727 `api-catalog`), JSON toolchains, and structured link graphs. |

## 2. Transcoding and Link Semantics

- **Explicit Context (`anchor`)**: Because a linkset document is fetched as its own standalone resource, links inside a linkset explicitly carry `anchor` URIs identifying the link context rather than implicitly assuming the linkset document's own URI.
- **Internationalized Parameters**: When transcoding between `application/linkset` and `application/linkset+json`, extended parameters (such as `title*`) follow RFC 8187 character-encoding and language-tagging rules so metadata round-trips cleanly without loss.
- **JSON-LD Context Discovery**: `application/linkset+json` documents can expose JSON-LD semantics via the `http://www.w3.org/ns/json-ld#context` link relation when consumed by linked-data clients.

## 3. Implementation Notes

- Prefer `application/linkset+json` for API discovery catalogs (such as `/.well-known/api-catalog` per RFC 9727) and validate required `anchor` and `rel` bindings before dispatching follow-up requests.
- Enforce bounded document sizes and strict URI validation when ingesting third-party linksets to mitigate SSRF and parser exhaustion risks.
  | Media Type | Format | Primary Use |
  |---|---|---|
  | `application/linkset` | Text format mirroring RFC 8288 HTTP `Link` header field-value syntax. | Lightweight line-oriented serialization and direct compatibility with existing `Link` header parsers. |

# Research Supplement: RFC 7303 XML Media Types

- **Batch**: `21513-b347` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C460`-`C462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: H. Thompson and C. Lilley, _XML Media Types_, RFC 7303, July 2014 -- https://www.rfc-editor.org/rfc/rfc7303

## 1. Media Type Family and Alignment of `text/xml` with `application/xml` (C460)

RFC 7303 obsoletes RFC 3023 and standardizes the MIME media types for XML documents and external parsed entities:

- **`application/xml`** and **`text/xml`**: Treated as **aliases** for generic XML documents. Historically RFC 3023 defaulted `text/xml` without a `charset` parameter to `us-ascii`, causing widespread corruption of UTF-8 XML served as `text/xml`. RFC 7303 (Section 9.2) eliminates that divergence: when `charset` is omitted on `text/xml`, it follows the exact same XML-processor encoding detection rules as `application/xml` (defaulting to UTF-8/UTF-16 per the XML specification, never `us-ascii`).
- **`application/xml-external-parsed-entity`** and **`text/xml-external-parsed-entity`**: For external parsed entities that are not standalone XML documents.
- **`application/xml-dtd`**: For external DTD subsets and parameter entities.
- **`+xml` Structured Syntax Suffix (Section 4)**: Specific XML vocabularies register subtypes ending in `+xml` (e.g., `image/svg+xml`, `application/atom+xml`, `application/problem+xml`), inheriting RFC 7303 charset determination and fragment-identifier rules unless overridden.

## 2. Character Encoding Precedence: BOM, `charset` Parameter, and XML Declaration (C461)

RFC 7303 Section 3.3 and Section 8 establish a strict precedence hierarchy for resolving the character encoding of an XML payload transferred over HTTP/MIME:

1. **Byte Order Mark (BOM) is Authoritative (Section 3.3)**: If a UTF-8 (`EF BB BF`) or UTF-16 (`FE FF` / `FF FE`) BOM is present at the start of the entity, it is **authoritative** and takes precedence over both the HTTP `Content-Type` `charset` parameter and the XML `encoding="..."` declaration.
2. **External `charset` Parameter (When Present and No Conflicting BOM)**: If the `Content-Type` header supplies an explicit `charset` parameter (e.g., `application/xml; charset=iso-8859-1`), it overrides the internal XML declaration (`<?xml version="1.0" encoding="..."?>`) -- though RFC 7303 strongly advises producers to omit `charset` or ensure it matches the XML encoding declaration to avoid transcoding mismatches.
3. **Omitted `charset` Parameter (Recommended Default)**: When `charset` is omitted (on either `application/xml`, `text/xml`, or `*/*+xml`), the XML processor determines encoding strictly via XML 1.0 Section 4.3.3: inspect BOM / initial bytes and the `<?xml ... encoding="..."?>` declaration, defaulting to **UTF-8** if neither is present.
4. **`UTF-16BE` / `UTF-16LE` Restriction**: When `charset=utf-16be` or `charset=utf-16le` is declared, a BOM MUST NOT be emitted (unlike `charset=utf-16`, where a BOM is required).

## 3. Fragment Identifiers, Security, and Spec-Gen Invariants (C462)

- **Fragment Identifier Semantics (Section 5)**: For `application/xml`, `text/xml`, and `+xml` types, fragment identifiers (`#frag`) conform to the W3C XPointer Framework: shorthand pointers (`#id`) resolve to elements with a matching XML ID (`xml:id`, DTD `ID` attribute, or schema ID), while scheme-based pointers (`#element(/1/2)`) follow registered XPointer schemes.
- **Security Considerations (Section 10)**: Generic XML processors face external entity resolution (XXE), DTD billion-laughs entity expansion, and charset-confusion attacks when intermediaries transcode `text/*` payloads without updating the internal `<?xml encoding="..."?>` declaration.
- **HTTP/MIME & XML Parser Test Targets**:
  1. Verify `text/xml` without `charset` decodes UTF-8 payloads (including non-ASCII characters) rather than failing or assuming `us-ascii`.
  2. Verify a UTF-8 BOM (`EF BB BF`) takes precedence over a conflicting `charset=iso-8859-1` header per RFC 7303 Section 3.3.
  3. Verify explicit `Content-Type: application/xml; charset=iso-8859-1` (without BOM) overrides an internal `encoding="utf-8"` declaration.
  4. Verify `+xml` subtypes (e.g., `application/atom+xml`) inherit omitted-`charset` UTF-8 detection identically to `application/xml`.
- **Primary Source**: H. Thompson and C. Lilley, *XML Media Types*, RFC 7303, July 2014 -- https://www.rfc-editor.org/rfc/rfc7303

# Research Supplement: PostgreSQL `xml2` Contrib Module (H490-H492)

- **Batch**: `21513-b371` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Appendix F: `xml2` -- XPath querying and XSLT functionality_, https://www.postgresql.org/docs/current/xml2.html

## 1. Purpose and Deprecation Status

The `xml2` contrib extension (installed via `CREATE EXTENSION xml2;`) provides legacy XPath querying and XSLT transformation functions operating on `text` XML payloads.

- **Deprecation Notice**: Since PostgreSQL 8.3, core PostgreSQL ships standards-based SQL/XML support (`xml` data type, `xpath()`, `XMLTABLE`, `xml_is_well_formed()`). The `xml2` API is incompatible with core SQL/XML and is officially deprecated, retained primarily for legacy applications and XSLT processing.

## 2. Scalar XPath and Well-Formedness Functions

| Function Signature                                                          | Return Type | Semantics                                                                                                                       |
| --------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `xml_valid(document text)`                                                  | `boolean`   | Alias for core `xml_is_well_formed()`; checks well-formedness only (not DTD/XSD schema validity).                               |
| `xpath_string(document text, query text)`                                   | `text`      | Evaluates XPath expression and casts result to `text`.                                                                          |
| `xpath_number(document text, query text)`                                   | `real`      | Evaluates XPath expression and casts result to `real`.                                                                          |
| `xpath_bool(document text, query text)`                                     | `boolean`   | Evaluates XPath expression and casts result to `boolean`.                                                                       |
| `xpath_nodeset(document text, query text [, toptag text] [, itemtag text])` | `text`      | Evaluates XPath and optionally wraps each matched node in `itemtag` and the whole set in `toptag` (empty string omits the tag). |
| `xpath_list(document text, query text [, sep text])`                        | `text`      | Concatenates multiple XPath values separated by `sep` (default `,`).                                                            |

## 3. Set-Returning `xpath_table()` and Multivalued Results

`xpath_table(key text, document text, relation text, xpaths text, criteria text) RETURNS SETOF record` evaluates a pipe-delimited list of XPath expressions (`xpaths`, separated by `|`) across rows of `relation` matching the `WHERE` predicate `criteria` (cannot be omitted; pass `'true'` or `'1=1'` for all rows).

- **Dynamic SQL Substitution**: `key`, `document`, `relation`, and `criteria` are substituted into an internal `SELECT` statement, so callers must never interpolate untrusted user input into these arguments.
- **Multivalued Expansion**: Because any XPath expression can match multiple nodes per document, `xpath_table` may emit more rows than input documents. Columns whose XPath returned fewer values than the longest multivalued match receive `NULL` in subsequent rows (requiring a self-join on `key` against a separate `xpath_table` call if single-valued attributes must repeat on every expanded row).

## 4. Migration and Engineering Takeaways

1. **Prefer core SQL/XML (`XMLTABLE` and `xpath()`) for all new schemas**: core `XMLTABLE` handles namespaces, typed columns, and `FOR ORDINALITY` without `text`-based dynamic SQL injection hazards.
2. **Audit `xml_valid()` callers**: the legacy name misleadingly suggests DTD/schema validation, whereas it only verifies XML syntax well-formedness.
3. **Isolate XSLT dependencies**: if a legacy system depends solely on `xml2` for XSLT transformations, plan to move XSLT rendering into application/worker services before future PostgreSQL major releases remove `xml2`.

- **Primary Source**: PostgreSQL Documentation, _Appendix F: `xml2` -- XPath querying and XSLT functionality_, https://www.postgresql.org/docs/current/xml2.html
  | Function Signature | Return Type | Semantics |
  | --- | --- | --- |
  | `xml_valid(document text)` | `boolean` | Alias for core `xml_is_well_formed()`; checks well-formedness only (not DTD/XSD schema validity). |
  | `xpath_string(document text, query text)` | `text` | Evaluates XPath expression and casts result to `text`. |
  | `xpath_number(document text, query text)` | `real` | Evaluates XPath expression and casts result to `real`. |
  | `xpath_bool(document text, query text)` | `boolean` | Evaluates XPath expression and casts result to `boolean`. |
  | `xpath_nodeset(document text, query text [, toptag text] [, itemtag text])` | `text` | Evaluates XPath and optionally wraps each matched node in `itemtag` and the whole set in `toptag` (empty string omits the tag). |
  | `xpath_list(document text, query text [, sep text])` | `text` | Concatenates multiple XPath values separated by `sep` (default `,`). |

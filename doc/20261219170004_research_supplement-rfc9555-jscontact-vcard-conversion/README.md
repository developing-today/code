# Research Supplement: RFC 9555 -- JSContact: Converting from and to vCard

- **Batch**: `21513-b403` (Track C, cells `C535-C537`)
- **Primary Source**: R. Stepanek and M. Loffredo, "JSContact: Converting from and to vCard," RFC 9555, Proposed Standard, May 2024: <https://www.rfc-editor.org/info/rfc9555/>

## 1. Bidirectional Conversion Model

RFC 9555 specifies deterministic conversion rules between vCard 4.0 (RFC 6350, plus RFC 9554 extensions) and JSContact (RFC 9553) for every IANA-registered element at publication time, as well as fallback mechanisms (Section 2.15) to preserve unknown or arbitrary properties and parameters across round trips.

## 2. Value Type Mappings and Preservation Rules

- **Primitive Types**: vCard `BOOLEAN` maps to JSContact `Boolean`; `INTEGER` maps to `Int`/`UnsignedInt`; `FLOAT` maps to `Number`; `TEXT`, `LANGUAGE-TAG` (RFC 5646), and `URI` (RFC 3986) map to `String`.
- **Temporal Nuances**: `TIMESTAMP` converts to `UTCDateTime` (or `Timestamp` for anniversaries), and `DATE` converts to `PartialDate` for anniversaries unless only a month or only a day is present. `TIME`, `DATE-TIME`, `DATE-AND-OR-TIME`, and partial month/day-only `DATE` values fall back to verbatim preservation (Section 2.15).
- **Parameter Aggregation (`ALTID`, `AUTHOR`, `AUTHOR-NAME`)**: `ALTID` combines related vCard properties into a single JSContact instance (and is preserved via Section 2.15 if needed), while RFC 9554 `AUTHOR` and `AUTHOR-NAME` on `NOTE` map directly to the JSContact `Note` `author.uri` and `author.name` fields.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9555 URL resolves.

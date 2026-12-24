# Research Supplement: RFC 9253 -- Support for iCalendar Relationships (C541-C543)

- **Batch**: `21513-b408` (`code-producer-seat`)
- **Track**: Track C (`C541-C543`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `01b25a55a101c2e13d7e8c705c32c2d6b81518a8`
- **Primary Sources**:
  - IETF RFC 9253 (Proposed Standard, August 2022, M. Douglass): https://www.rfc-editor.org/info/rfc9253/
  - IETF RFC 10051 (Task Extensions to iCalendar referencing RFC 9253): https://www.rfc-editor.org/info/rfc10051/

## 1. Specification Summary

**RFC 9253** (_Support for iCalendar Relationships_, Standards Track, August 2022) updates the **iCalendar (RFC 5545)** `RELATED-TO` property to express project-management dependencies and temporal links, and introduces three new properties -- **`LINK`**, **`CONCEPT`**, and **`REFID`** -- for associating calendar components (`VEVENT`, `VTODO`, etc.) with external resources, typed taxonomies, and shared grouping keys.

## 2. Extended Properties and Parameters

1. **`RELATED-TO`, Extended `RELTYPE`, and `GAP`**:
   - Extends `RELATED-TO` to accept **URI** values in addition to UIDs.
   - Adds new `RELTYPE` values covering temporal scheduling and project-management relationships (such as `DEPENDS-ON` and start/finish temporal constraints alongside parent/child links).
   - Introduces the **`GAP`** parameter to encode explicit lead and lag durations between linked components (noting that implementations must guard against extremely large `GAP` values causing unexpected scheduling behavior).
2. **`LINK` Property**: Associates a calendar component with external contextual resources via URI and `LINKREL` relation types (for example, `LINKREL=describedby` referencing an email `mid:` URI or external artifact).
3. **`CONCEPT` Property**: Identifies the semantic type or classification of an event or task using a URI (e.g., `CONCEPT:http://example.com/task/delivery`).
4. **`REFID` Property**: Carries an opaque grouping key allowing applications to cluster related tasks or events under a shared reference identifier.

## 3. Relevance to `developing-today/code`

- **Task-Graph and Calendar Interoperability**: RFC 9253 defines a standardized wire representation for dependency DAGs (`RELATED-TO` + `DEPENDS-ON` + `GAP`), cross-links (`LINK`), and grouping keys (`REFID`) that maps cleanly onto local-first issue/task trackers exporting or syncing iCalendar feeds.

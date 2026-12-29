# Research Supplement: RFC 8984 JSCalendar JSON Representation of Calendar Data (C496-C498)

- **Batch**: `21513-b374` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: N. Jenkins & R. Stepanek, _JSCalendar: A JSON Representation of Calendar Data_, RFC 8984 (Proposed Standard, July 2021), https://www.rfc-editor.org/info/rfc8984/

## 1. Design Goals vs. iCalendar and jCal

RFC 8984 defines a JSON data model for calendar events (`Event`), tasks (`Task`), and collections (`Group`). Unlike jCal (which mechanically maps iCalendar RFC 5545 syntax into nested JSON arrays), JSCalendar designs a native key-value JSON model that remains semantically compatible with common iCalendar data while eliminating parser-level ambiguities:

- **I-JSON Baseline**: Every JSCalendar object MUST be valid I-JSON (RFC 7493), with case-sensitive property names and values and explicit mandatory vs. optional property rules.
- **Single Canonical Representation**: Wherever possible, JSCalendar allows only one way to express a given semantic value, minimizing interoperability drift across calendar clients and servers.
- **Extensible Without Core Revision**: New properties and components can be registered without updating RFC 8984.

## 2. Strict Date-Time, Duration, and PatchObject Rules

| Element                          | Normative RFC 8984 Constraint                                                                                                                                        | Example                                                                                                          |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **Date-Time Fractional Seconds** | MUST NOT include fractional seconds unless non-zero, and MUST NOT include trailing zeros.                                                                            | `2010-10-10T10:10:10.003Z` is valid; `2010-10-10T10:10:10.000Z` is **invalid** (must be `2010-10-10T10:10:10Z`). |
| **Duration / SignedDuration**    | Abstract count of weeks, days, hours, minutes, and/or seconds; same no-zero / no-trailing-zero rule on fractional seconds. `signed-duration = ["+" / "-"] duration`. | `PT15M`, `-PT30M` (for trigger offsets).                                                                         |
| **PatchObject**                  | JSON Pointer map used for recurrence overrides and localization patches: `null` removes the target property (no-op if absent); non-`null` adds or replaces it.       | `{"title": "Rescheduled", "description": null}`                                                                  |

## 3. Engineering Takeaways

1. **Normalize timestamps before serializing or hashing JSCalendar payloads**: stripping `.000` and trailing fractional zeros is mandatory for spec compliance and ensures recurrence-ID keys compare equal by string equality.
2. **Use `PatchObject` for recurring event exceptions**: representing per-occurrence overrides as sparse pointer patches avoids duplicating unchanged attendee lists, alarms, and descriptions across every modified instance.
3. **Validate strict I-JSON on ingest** so duplicate object keys or out-of-range integers never produce divergent views between JMAP/CalDAV servers and web clients.

- **Primary Source**: N. Jenkins & R. Stepanek, _JSCalendar: A JSON Representation of Calendar Data_, RFC 8984 (Proposed Standard, July 2021), https://www.rfc-editor.org/info/rfc8984/
  | Element | Normative RFC 8984 Constraint | Example |
  | --- | --- | --- |
  | **Date-Time Fractional Seconds** | MUST NOT include fractional seconds unless non-zero, and MUST NOT include trailing zeros. | `2010-10-10T10:10:10.003Z` is valid; `2010-10-10T10:10:10.000Z` is **invalid** (must be `2010-10-10T10:10:10Z`). |
  | **Duration / SignedDuration** | Abstract count of weeks, days, hours, minutes, and/or seconds; same no-zero / no-trailing-zero rule on fractional seconds. `signed-duration = ["+" / "-"] duration`. | `PT15M`, `-PT30M` (for trigger offsets). |
  | **PatchObject** | JSON Pointer map used for recurrence overrides and localization patches: `null` removes the target property (no-op if absent); non-`null` adds or replaces it. | `{"title": "Rescheduled", "description": null}` |

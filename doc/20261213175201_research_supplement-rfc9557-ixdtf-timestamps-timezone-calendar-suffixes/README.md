# Research Supplement: RFC 9557 -- Internet Extended Date/Time Format (IXDTF)

- **Batch**: `21513-b120` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C157`-`C159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Internet Extended Date/Time Format (IXDTF) timestamp extensions, bracketed time-zone and calendar suffix tags, and critical-flag parsing rules defined in [RFC 9557: Date and Time on the Internet: Timestamps with Additional Information](https://www.rfc-editor.org/info/rfc9557/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Extending RFC 3339 Without Breaking Exact Instants

- **RFC 3339 Baseline**: RFC 3339 represents an exact UTC instant plus a numeric local offset (e.g., `2026-12-13T17:52:00-06:00`), which is insufficient for recurring local wall-clock schedules across Daylight Saving Time (DST) transitions or non-Gregorian calendars.
- **Bracketed Suffixes**: RFC 9557 extends RFC 3339 by appending optional bracketed suffixes after the numeric offset:
  - **Time Zone Suffix**: `[America/Chicago]` or `[+02:00]`, identifying the IANA Time Zone Database zone alongside the numeric offset.
  - **Key-Value Suffix Tags**: `[u-ca=hebrew]` (Unicode BCP 47 calendar identifier) or other registered extension tags (`key=value`).
- **`Z` vs. `-00:00` Semantics**: RFC 9557 clarifies RFC 3339's offset convention: `Z` indicates UTC with no local-offset assertion, whereas `-00:00` explicitly indicates UTC while stating that the local time zone offset is unknown.

### 2.2 The Critical Flag (`!`) & Disambiguation

- **Elective vs. Critical Suffixes**: By default, a bracketed suffix without a leading `!` (e.g., `[America/Chicago]`) is elective -- parsers that do not recognize a tag or zone MAY ignore it. Prefixing a suffix with `!` (e.g., `[!America/Chicago]` or `[!u-ca=iso8601]`) marks it **critical**, requiring any receiver that does not understand or support that suffix to reject the timestamp rather than silently dropping semantic information.
- **Offset vs. Zone Conflicts**: Because IANA tzdb rules can change between when a future timestamp is serialized and when it is parsed, systems storing future civil times should record the IANA time zone suffix and explicitly define a conflict-resolution policy (keep offset, keep wall-clock time in zone, or reject).

## 3. Architecture & Operational Guardrails

| Hazard                                                               | Root Cause                                                                                   | Guardrail                                                                                                              |
| -------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Silent 1-hour shift on future scheduled events after DST law changes | Storing only a fixed RFC 3339 numeric offset (`-06:00`) without an IANA time zone identifier | Serialize future civil schedules with RFC 9557 IANA zone suffixes (e.g., `2027-03-15T09:00:00-05:00[America/Chicago]`) |
| Downstream parser silently drops required calendar/zone semantics    | Emitting an unflagged suffix when strict interpretation is mandatory                         | Prefix mandatory suffixes with the RFC 9557 critical flag (`[!...]`) so non-supporting parsers fail closed             |
| Ambiguous UTC origin vs. unknown local offset                        | Treating `Z` and `-00:00` interchangeably when logging user-originated timestamps            | Follow RFC 9557 semantics: use `-00:00` when the instant is UTC and local offset is unknown                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9557: Date and Time on the Internet: Timestamps with Additional Information -- RFC Editor](https://www.rfc-editor.org/info/rfc9557/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Downstream parser silently drops required calendar/zone semantics | Emitting an unflagged suffix when strict interpretation is mandatory | Prefix mandatory suffixes with the RFC 9557 critical flag (`[!...]`) so non-supporting parsers fail closed |
  | Ambiguous UTC origin vs. unknown local offset | Treating `Z` and `-00:00` interchangeably when logging user-originated timestamps | Follow RFC 9557 semantics: use `-00:00` when the instant is UTC and local offset is unknown |

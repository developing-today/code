# RFC 9581: CBOR Tags for Time, Duration, and Period (Tags 1001, 1002, 1003)

- **Batch**: `21513-b246` (`code-producer-seat`)
- **Track / Cells**: Track C (`C325`-`C327`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Motivation Beyond CBOR Tags 0 and 1

Base CBOR (RFC 8949) defines Tag `0` (RFC 3339 date/time text string) and Tag `1` (epoch-based POSIX numeric timestamp) strictly on the UTC timescale without native fields for TAI, sub-second integer precision without floating-point rounding, clock quality metadata, durations, or intervals.

**RFC 9581** (August 2024) registers three structured CBOR tags in the IANA CBOR Tags registry:

| Tag    | CBOR Major Type      | Semantics                                                                                                                                 |
| ------ | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `1001` | Map (major type 5)   | **Extended time**: epoch-anchored instant with timescale, precision, IXDTF hints, and clock quality metadata.                             |
| `1002` | Map (major type 5)   | **Duration**: elapsed interval in SI seconds (structurally identical to tag `1001`, without an implied epoch).                            |
| `1003` | Array (major type 4) | **Period**: specific time interval encoded as `[start, end]`, `[start, null, duration]`, or `[null, end, duration]` using unwrapped maps. |

## 2. Extended Time Map Keys (IANA Time Tag Map Keys Registry)

Map keys use positive integers for **critical** semantics (must be understood by the decoder) and negative integers for **elective** hints or precision/quality attributes:

| Key                                   | Semantics                                                               | Notes                                                                                                                         |
| ------------------------------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `1`, `4`, `5`                         | Base time value (CBOR tag 1, decimal fraction tag 4, or bigfloat tag 5) | At most one base time key per extended time map.                                                                              |
| `13` / `-13`                          | Timescale (critical / elective)                                         | `0` = UTC (POSIX epoch); `1` = TAI (PTP epoch, 1970-01-01T00:00:00 TAI per IEEE 1588).                                        |
| `-3`, `-6`, `-9`, `-12`, `-15`, `-18` | Sub-second integer precision                                            | Milliseconds (`-3`), microseconds (`-6`), nanoseconds (`-9`), picoseconds (`-12`), femtoseconds (`-15`), attoseconds (`-18`). |
| `10` / `-10`, `11` / `-11`            | IXDTF Time Zone Hint & Suffix Info (critical / elective)                | Carries RFC 9557 (IXDTF) time zone and calendar suffixes.                                                                     |
| `-2`, `-4`, `-5`, `-7`, `-8`          | Clock quality metadata                                                  | Clock Class (`-2`), Clock Accuracy (`-4`), Offset-Scaled Log Variance (`-5`), Uncertainty (`-7`), Guarantee (`-8`).           |

## 3. Period Encoding (`1003`)

Tag `1003` wraps a 2- or 3-element array of unwrapped extended-time / duration maps:

- **Start + End**: `1003([start_map, end_map])`
- **Start + Duration**: `1003([start_map, null, duration_map])`
- **End + Duration**: `1003([null, end_map, duration_map])`

## 4. Sources

- RFC 9581: CBOR Tags for Time, Duration, and Period: https://www.rfc-editor.org/info/rfc9581/
- IANA CBOR Tags Registry: https://www.iana.org/assignments/cbor-tags
  | Tag | CBOR Major Type | Semantics |
  | --- | --- | --- |
  | `1001` | Map (major type 5) | **Extended time**: epoch-anchored instant with timescale, precision, IXDTF hints, and clock quality metadata. |
  | `1002` | Map (major type 5) | **Duration**: elapsed interval in SI seconds (structurally identical to tag `1001`, without an implied epoch). |
  | Key | Semantics | Notes |
  | --- | --- | --- |
  | `1`, `4`, `5` | Base time value (CBOR tag 1, decimal fraction tag 4, or bigfloat tag 5) | At most one base time key per extended time map. |
  | `13` / `-13` | Timescale (critical / elective) | `0` = UTC (POSIX epoch); `1` = TAI (PTP epoch, 1970-01-01T00:00:00 TAI per IEEE 1588). |
  | `-3`, `-6`, `-9`, `-12`, `-15`, `-18` | Sub-second integer precision | Milliseconds (`-3`), microseconds (`-6`), nanoseconds (`-9`), picoseconds (`-12`), femtoseconds (`-15`), attoseconds (`-18`). |
  | `10` / `-10`, `11` / `-11` | IXDTF Time Zone Hint & Suffix Info (critical / elective) | Carries RFC 9557 (IXDTF) time zone and calendar suffixes. |
  | `-2`, `-4`, `-5`, `-7`, `-8` | Clock quality metadata | Clock Class (`-2`), Clock Accuracy (`-4`), Offset-Scaled Log Variance (`-5`), Uncertainty (`-7`), Guarantee (`-8`). |

# RFC 3339: Date and Time on the Internet (Timestamps and Local Offset Semantics)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b214` / Track C (`C283`-`C285`)
- **Primary References**:
  - G. Klyne, C. Newman, _Date and Time on the Internet: Timestamps_, IETF RFC 3339, Standards Track, July 2002 (`https://www.rfc-editor.org/info/rfc3339/`).
  - SEDATE / IXDTF update to RFC 3339 Section 4.3 (`https://datatracker.ietf.org/doc/html/draft-ietf-sedate-datetime-extended-11`).

## 1. Profile of ISO 8601

RFC 3339 defines a strict, unambiguous Internet Date/Time Format representing a **single instant in time** in the Gregorian calendar (intervals and durations are out of scope). It is a conformant subset of ISO 8601 extended format that simplifies parsing by making punctuation (`-`, `:`) and all date/time fields mandatory:

- Canonical example: `1985-04-12T23:20:50.52Z`
- **Restricted Hour Range**: Unlike ISO 8601 (which permits hour `24`), RFC 3339 allows only hours `00` through `23` to eliminate midnight ambiguity.
- **Separator**: `T` separates `full-date` and `full-time` (applications may optionally permit a space character for human readability).
- **Leap Years**: 4-digit years satisfy `(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0))`.

## 2. Numeric Local Offsets and `Z` vs `+00:00` vs `-00:00`

- **Offset Sign Convention (Section 4.2)**: Numeric offsets equal `local time minus UTC`. To recover UTC, subtract the offset from local time (e.g., `18:50:00-04:00` equals `22:50:00Z`).
- **`Z` ("Zulu") Suffix**: Denotes a UTC offset of `00:00`.
- **Section 4.3 Semantics & IXDTF Update**:
  - Originally, RFC 3339 assigned `+00:00` and `Z` to mean "UTC is the preferred reference point" and `-00:00` to mean "time in UTC is known, but local offset is unknown."
  - Because ISO 8601:2000 and later disallow `-00:00`, interoperability practice converged on using `Z` for unknown local offset. The IETF SEDATE update to RFC 3339 Section 4.3 formally aligns `Z` with "UTC known, local offset unknown," while `+00:00` retains "UTC is the preferred reference point."

## 3. Leap Seconds

- RFC 3339 grammar permits `60` in the seconds field for positive leap seconds, but applications SHOULD NOT generate timestamps containing inserted leap seconds until after those leap seconds have been officially announced.

## 4. Spec-Gen and Verification Implications

- API and audit-log timestamp specifications should cite RFC 3339 explicitly, reject hour `24` and omitted offsets, distinguish `Z` (unknown local offset) from `+00:00` (explicit UTC reference) when local-offset semantics matter, and avoid emitting `-00:00` for ISO 8601:2000+ interoperability.
  - G. Klyne, C. Newman, *Date and Time on the Internet: Timestamps*, IETF RFC 3339, Standards Track, July 2002 (`https://www.rfc-editor.org/info/rfc3339/`).

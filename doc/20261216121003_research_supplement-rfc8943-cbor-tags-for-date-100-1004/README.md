# RFC 8943: CBOR Tags for Date (Tags `1004` and `100`)

- **Batch**: `21513-b250` (`Track C`, cells `C331`-`C333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - M. Jones, A. Nadalin, J. Richter, "Concise Binary Object Representation (CBOR) Tags for Date", RFC 8943 (Informational, November 2020): https://www.rfc-editor.org/info/rfc8943/
  - Draft reference (pre-RFC 8943 text): https://datatracker.ietf.org/doc/html/draft-ietf-cbor-date-tag-04

## 1. Motivation: Calendar Dates Without Time-of-Day or Time Zones

Core CBOR (RFC 8949, formerly RFC 7049) defines Tag `0` (RFC 3339 date/time string) and Tag `1` (epoch-based numeric timestamp) for instants in time, but neither is valid for pure calendar dates such as birth dates, document expiration dates, or accounting dates. Emitting a bare `YYYY-MM-DD` string inside Tag `0` violates RFC 8949 Section 3.4.1 because Tag `0` requires a full RFC 3339 `date-time` with time and offset.

RFC 8943 closes this gap by registering two dedicated CBOR tags representing **Gregorian calendar dates** with **no time of day, no time zone, and no leap-second semantics**.

## 2. Tag Definitions & Examples

| CBOR Tag                | Underlying Data Item                              | Semantics                                                                   | Example (`1940-10-09`) | Example (`1980-12-08`) |
| ----------------------- | ------------------------------------------------- | --------------------------------------------------------------------------- | ---------------------- | ---------------------- |
| **`1004`**              | UTF-8 text string (major type 3)                  | RFC 3339 `full-date` format (`YYYY-MM-DD`, Gregorian calendar).             | `1004("1940-10-09")`   | `1004("1980-12-08")`   |
| **`100`** (ASCII `'d'`) | Unsigned or negative integer (major types 0 or 1) | Signed count of days since the Gregorian epoch date `1970-01-01` (day `0`). | `100(-10676)`          | `100(3994)`            |

### Key Semantic Rules

- **Epoch Independence from UTC Instant**: Although Tag `100` shares the calendar date `1970-01-01` with the POSIX epoch (`1970-01-01T00:00:00Z`), Tag `100` does **not** denote midnight UTC or any time zone -- it denotes only the calendar date.
- **Day of Week**: Neither tag explicitly encodes the day of the week; consumers derive it deterministically from the Gregorian date when needed.
- **No Floating-Point Payload for Tag `100`**: Unlike Tag `1` (which allows integers or floats for fractional seconds), Tag `100` restricts its payload strictly to unsigned or negative integers.

## 3. Comparison, Wire Size & Interoperability

- **Direct Comparison**:
  - Tag `1004` values compare chronologically via standard lexicographical string comparison because `YYYY-MM-DD` places fixed-width digits from most significant to least significant.
  - Tag `100` values compare chronologically via standard signed integer comparison.
  - Comparing a pure calendar date (Tag `100` or `1004`) against a timestamp (Tag `0` or `1`) is intentionally out of scope unless the application explicitly augments the date with a time of day and time zone.
- **Compactness vs. Human Readability**:
  - Tag `100` encodes contemporary dates in 4-5 bytes total (tag + 2-byte integer) and avoids string parsing on constrained devices.
  - Tag `1004` encodes in 14 bytes (3-byte tag + 1-byte string header + 10-byte `YYYY-MM-DD` string) and aligns directly with JSON/RFC 3339 `full-date` schemas (for example, ISO 18013-5 mobile driver's licenses).
- **Deterministic Encoding (RFC 8949)**: Encoders targeting deterministic CBOR must emit the preferred minimal-width integer encoding for both the tag number and (for Tag `100`) the signed day offset.

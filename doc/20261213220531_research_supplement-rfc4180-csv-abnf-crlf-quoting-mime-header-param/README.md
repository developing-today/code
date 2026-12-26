# Research Supplement: RFC 4180 -- `CSV` ABNF Grammar, Quoting Rules & `text/csv` MIME Parameters

- **Batch**: `21513-b129` (`code-producer-seat`)
- **Track / Cells**: Track C (`C169`-`C171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the formal Comma-Separated Values (`CSV`) grammar, quoting/escaping rules, whitespace preservation, and MIME type registration from [RFC 4180: Common Format and MIME Type for Comma-Separated Values (CSV) Files](https://www.rfc-editor.org/info/rfc4180/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Record Framing, Header Line & Whitespace Preservation

- **CRLF Delimiting & Optional Final Break**: Each record occupies a separate line delimited by `CRLF` (`\r\n`), and the final record in the file may or may not end with a trailing `CRLF` (`file = [header CRLF] record *(CRLF record) [CRLF]`).
- **Optional Header Row & MIME Parameter**: An optional first line may carry field names matching the column count of subsequent records; its presence or absence should be signaled via the optional `header` parameter on the `text/csv` MIME type (`header=present` or `header=absent`).
- **Whitespace & Trailing Commas**: Spaces are explicitly considered part of a field value and **must not** be trimmed by compliant parsers. Each line should contain the same number of fields, and the last field in a record must not be followed by a trailing comma.

### 2.2 Double-Quote Enclosure & Escaping

- **When Quotes Are Required**: Fields containing line breaks (`CRLF`), double quotes (`"`), or commas (`,`) must be enclosed in double quotes. Unquoted fields must not contain embedded double quotes.
- **Doubled-Quote Escaping**: Inside a double-quoted field, a literal double-quote character is escaped by doubling it (`""`), e.g. `"b""bb"` decodes to `b"bb`. Backslash escaping (`\"`) is **not** part of RFC 4180 and causes cross-parser corruption when mixed with strict RFC 4180 readers.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                       | Guardrail                                                                                                        |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- |
| Silent record corruption on embedded newlines               | Splitting CSV inputs with naive `line.split(",")` or line-by-line iterators before quote parsing | Always parse with a state-machine RFC 4180 CSV parser that handles multi-line quoted fields                      |
| Data corruption from backslash-escaped quotes               | Emitting `\"` instead of `""` inside quoted fields                                               | Strictly escape internal double quotes as `""` and reject or normalize non-RFC escape modes explicitly           |
| Accidental whitespace stripping or header misinterpretation | Trimming unquoted field spaces or guessing whether row 1 is a header                             | Preserve literal spaces per RFC 4180 and declare `text/csv; header=present` (or `absent`) on HTTP/MIME transfers |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 4180: Common Format and MIME Type for Comma-Separated Values (CSV) Files -- RFC Editor](https://www.rfc-editor.org/info/rfc4180/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent record corruption on embedded newlines | Splitting CSV inputs with naive `line.split(",")` or line-by-line iterators before quote parsing | Always parse with a state-machine RFC 4180 CSV parser that handles multi-line quoted fields |
  | Data corruption from backslash-escaped quotes | Emitting `\"` instead of `""` inside quoted fields | Strictly escape internal double quotes as `""` and reject or normalize non-RFC escape modes explicitly |
  | Accidental whitespace stripping or header misinterpretation | Trimming unquoted field spaces or guessing whether row 1 is a header | Preserve literal spaces per RFC 4180 and declare `text/csv; header=present` (or `absent`) on HTTP/MIME transfers |

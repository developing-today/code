# Research Supplement: RFC 5260 -- Sieve Email Filtering: Date and Index Extensions

- **Track / Cells**: Track C (`C649-C651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: N. Freed, _Sieve Email Filtering: Date and Index Extensions_, RFC 5260 (Standards Track), July 2008, <https://www.rfc-editor.org/info/rfc5260/> (DOI: `10.17487/RFC5260`)
- **Related Standards**: RFC 5228 (_Sieve: An Email Filtering Language_), RFC 5230 (_Sieve Email Filtering: Vacation Extension_), RFC 2822 (_Internet Message Format_)

## 1. Executive Summary

RFC 5260 defines two independent Sieve (RFC 5228) extensions:

1. **`date`** (capability string `"date"`): Adds the `date` test for extracting and comparing normalized date-time components from message header fields (such as `Date:` or `Received:`), and the `currentdate` test for evaluating rules against the delivery-time clock.
2. **`index`** (capability string `"index"`): Adds the `:index <number>` and `:last` tagged arguments to the `header`, `address`, and `date` tests so scripts can target a specific occurrence of a repeated header field (for example, the first or second `Received:` header).

## 2. The `date` and `currentdate` Tests (Sections 4--5)

### 2.1 Timezone Selection (`:zone` and `:originalzone`)

- `:zone "<offset>"` converts the parsed timestamp to a specific numeric UTC offset (`+hhmm` or `-hhmm`) before extracting `date-part`.
- `:originalzone` preserves the timezone offset present in the header field itself (valid on `date`, not on `currentdate`).
- If both `:zone` and `:originalzone` are omitted, RFC 5260 mandates using the server's local timezone.

### 2.2 Standardized `date-part` Values (Section 4.2)

All `date-part` names are case-insensitive and produce canonical string representations suitable for lexicographic or numeric Sieve comparators:

| `date-part` | Format / Range          | Notes                                                                               |
| ----------- | ----------------------- | ----------------------------------------------------------------------------------- |
| `"year"`    | `"0000"`..`"9999"`      | Four-digit Gregorian year                                                           |
| `"month"`   | `"01"`..`"12"`          | Two-digit zero-padded month                                                         |
| `"day"`     | `"01"`..`"31"`          | Two-digit zero-padded day of month                                                  |
| `"date"`    | `"yyyy-mm-dd"`          | ISO calendar date                                                                   |
| `"julian"`  | Integer string          | Modified Julian Day (days since 1858-11-17 00:00 UTC; regular JD minus `2400000.5`) |
| `"hour"`    | `"00"`..`"23"`          | Two-digit hour                                                                      |
| `"minute"`  | `"00"`..`"59"`          | Two-digit minute                                                                    |
| `"second"`  | `"00"`..`"60"`          | Includes leap second `"60"`                                                         |
| `"time"`    | `"hh:mm:ss"`            | 24-hour clock time                                                                  |
| `"iso8601"` | Restricted ISO 8601     | Full normalized timestamp                                                           |
| `"std11"`   | RFC 2822 `Date:` format | Standard email date format                                                          |
| `"zone"`    | `"+hhmm"` / `"-hhmm"`   | Offset of 0 (Zulu) always carries `+` (`"+0000"`)                                   |
| `"weekday"` | `"0"`..`"6"`            | `"0"` = Sunday, `"1"` = Monday, ..., `"6"` = Saturday                               |

### 2.3 `currentdate` Execution Consistency (Section 5)

- All `currentdate` tests within a single Sieve script execution **MUST** evaluate against the same frozen instant in time so compound rules (e.g., checking `"date"` and `"hour"` across separate branches) cannot observe clock skew mid-script.
- The `:count` value of a `currentdate` test is always `1`.

## 3. The `index` Extension (Section 6)

- Adds `:index <number>` (1-based index into matching header fields, counting from the top of the message) and optional `:last` (which reverses counting to start from the bottom-most matching header).
- Using `:last` without `:index` is a syntax error.
- Crucially enables reliable filtering on multi-valued headers like `Received:` (for example, `date :index 1 :zone "+0000" "received" "hour" ...` to inspect the timestamp added by the local receiving MTA rather than a forged upstream `Received:` header).

## 4. Security & Implementation Considerations (Section 7)

- **Header Forgery**: The `Date:` header is client-supplied and trivially spoofed; scripts enforcing time-window policies should prefer `currentdate` or `:index 1` on a trusted local MTA `Received:` header.
- **Deterministic Evaluation**: Freezing the `currentdate` clock once per script evaluation avoids non-deterministic rule behavior across midnight or timezone boundaries.

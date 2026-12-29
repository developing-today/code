# Research Supplement: TOML v1.0.0 -- Keys, Inline Tables, Arrays of Tables & Date-Time Semantics

- **Batch**: `21513-b133` (`code-producer-seat`)
- **Track / Cells**: Track C (`C175`-`C177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes lexical rules, key/table disambiguation, inline-table restrictions, and date-time truncation semantics from the [TOML v1.0.0 Specification](https://toml.io/en/v1.0.0).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Encoding, Keys & Duplicate-Key Rejection

- **Strict Lexical Baseline**: A TOML v1.0.0 file MUST be valid UTF-8, is **case-sensitive**, recognizes only space (`0x20`) and tab (`0x09`) as whitespace and LF (`0x0A`) or CRLF (`0x0D 0x0A`) as newlines, and forbids control characters other than tab (`U+0000`-`U+0008`, `U+000A`-`U+001F`, `U+007F`) inside comments.
- **Bare, Quoted & Dotted Keys**: Bare keys allow only `A-Za-z0-9_-` (digit-only bare keys like `1234` are valid and always parsed as strings; dotted numeric keys like `3.14159` parse as nested two-part string keys, not floats). Unspecified values (`key =`) and duplicate key definitions are strictly invalid.

### 2.2 Inline Tables, Arrays of Tables & Date-Time Precision

- **Inline Tables vs. Arrays**: Unlike standard arrays (which may span multiple lines and permit trailing commas and embedded comments), TOML v1.0.0 **inline tables** (`{ ... }`) MUST appear on a single line (no newlines between braces unless inside a value) and **forbid trailing commas**.
- **Arrays of Tables (`[[...]]`)**: Each `[[name]]` header appends a new table element in encounter order; nested sub-tables (`[a.b]` or `[[a.b]]`) bind to the most recently defined parent array element.
- **Offset vs. Local Date-Time & Truncation**: TOML distinguishes four temporal types -- **Offset Date-Time** (RFC 3339 instant), **Local Date-Time** (civil wall-clock time without timezone), **Local Date**, and **Local Time**. Implementations must support at least millisecond fractional-second precision, and any excess fractional precision **MUST be truncated, not rounded**.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                                    | Guardrail                                                                                                                   |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Silent config corruption across parsers                | Relying on non-standard multi-line inline tables or trailing commas inside `{ ... }` (invalid in TOML v1.0.0) | Use standard `[table]` sections for multi-line structures and validate configs against strict TOML v1.0.0 parsers           |
| Sub-millisecond timestamp drift or off-by-one rounding | Rounding excess fractional seconds instead of truncating as required by TOML v1.0.0                           | Truncate sub-precision fractional seconds during parsing and keep Offset Date-Time distinct from Local Date-Time in schemas |
| Ambiguous dotted numeric keys                          | Writing unquoted numeric dotted keys (e.g., `1.2 = "a"`) that readers mistake for floats                      | Quote non-identifier keys explicitly and reject duplicate/reopened key definitions during config linting                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [TOML v1.0.0 Specification -- toml.io](https://toml.io/en/v1.0.0)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent config corruption across parsers | Relying on non-standard multi-line inline tables or trailing commas inside `{ ... }` (invalid in TOML v1.0.0) | Use standard `[table]` sections for multi-line structures and validate configs against strict TOML v1.0.0 parsers |
  | Sub-millisecond timestamp drift or off-by-one rounding | Rounding excess fractional seconds instead of truncating as required by TOML v1.0.0 | Truncate sub-precision fractional seconds during parsing and keep Offset Date-Time distinct from Local Date-Time in schemas |
  | Ambiguous dotted numeric keys | Writing unquoted numeric dotted keys (e.g., `1.2 = "a"`) that readers mistake for floats | Quote non-identifier keys explicitly and reject duplicate/reopened key definitions during config linting |

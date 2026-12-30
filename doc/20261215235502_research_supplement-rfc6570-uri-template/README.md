# RFC 6570: URI Template Expansion Semantics

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track C (`C301`-`C303`)
- **Batch**: `21513-b228` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Conformance Levels

RFC 6570 (Gregorio, Fielding, Hadley, Nottingham, Orchard; March 2012) defines a compact syntax for describing a range of URIs via variable expansion (`expression = "{" [ operator ] variable-list "}"`). Implementations are classified into four progressive conformance levels:

- **Level 1**: Simple string expansion (`{var}`) with a single scalar variable.
- **Level 2**: Adds reserved string expansion (`{+var}`) and fragment expansion (`{#var}`).
- **Level 3**: Adds multiple comma-separated variables per expression and operators `.`, `/`, `;`, `?`, `&`.
- **Level 4**: Adds value modifiers -- prefix length (`:max-length`) and composite explode (`*`) -- for lists and associative arrays (maps).

## 2. Expression Operators

| Operator | Name                 | Prefix   | Separator | Named? | Allowed Unencoded Characters        |
| -------- | -------------------- | -------- | --------- | ------ | ----------------------------------- |
| _(none)_ | Simple string        | _(none)_ | `,`       | No     | Unreserved only                     |
| `+`      | Reserved expansion   | _(none)_ | `,`       | No     | Unreserved + Reserved + valid `%HH` |
| `#`      | Fragment expansion   | `#`      | `,`       | No     | Unreserved + Reserved + valid `%HH` |
| `.`      | Label (dot-prefix)   | `.`      | `.`       | No     | Unreserved only                     |
| `/`      | Path segment         | `/`      | `/`       | No     | Unreserved only                     |
| `;`      | Path-style parameter | `;`      | `;`       | Yes    | Unreserved only                     |
| `?`      | Form-style query     | `?`      | `&`       | Yes    | Unreserved only                     |
| `&`      | Query continuation   | `&`      | `&`       | Yes    | Unreserved only                     |

Reserved operators (`=`, `,`, `!`, `@`, `|`) are reserved for future extensions and must not be silently treated as simple variables.

## 3. Value Modifiers, Undefined Values, and Encoding

- **Prefix Modifier (`:max-length`, Section 2.4.1)**: Truncates a scalar string to at most `max-length` Unicode code points (for example `{?var:3}` -> `?var=val`), commonly used for hierarchical hash-prefix partitioning. Prefix modifiers are **not applicable** to composite values (lists or maps).
- **Explode Modifier (`*`, Section 2.4.2)**: Expands composite lists and associative maps using the operator's separator instead of commas:
  - `{?list}` -> `?list=red,green,blue` vs. `{?list*}` -> `?list=red&list=green&list=blue`.
  - `{?keys*}` emits each map key as its own `k=v` query parameter.
- **Undefined Semantics**: `null`, omitted variables, empty lists, and empty maps are treated as undefined and skipped cleanly (including omitting the operator prefix when all variables in an expression are undefined). Empty strings `""` are defined and still emit keys/separators per operator rules.
- **Percent-Encoding**: Ordinary operators encode `%` (preventing double-encoding ambiguity), whereas reserved (`+`) and fragment (`#`) expansions preserve valid `%HH` triplets and reserved delimiters.

## 4. Security and Validation Guardrails

1. Never use `{+var}` for untrusted user input inside authority or path-sensitive positions without validating the expanded URI against an allowlist, because reserved characters (`/`, `?`, `#`, `@`) are not escaped.
2. Count `:max-length` in Unicode code points (not UTF-8 bytes) before percent-encoding so multi-byte characters are never split mid-sequence.
3. Reject malformed templates or reserved operator characters explicitly rather than falling back to literal pass-through.

## 5. Primary Sources

- RFC 6570, URI Template: https://www.rfc-editor.org/info/rfc6570/
  | Operator | Name | Prefix | Separator | Named? | Allowed Unencoded Characters |
  | --- | --- | --- | --- | --- | --- |
  | _(none)_ | Simple string | _(none)_ | `,` | No | Unreserved only |
  | `+` | Reserved expansion | _(none)_ | `,` | No | Unreserved + Reserved + valid `%HH` |
  | `#` | Fragment expansion | `#` | `,` | No | Unreserved + Reserved + valid `%HH` |
  | `.` | Label (dot-prefix) | `.` | `.` | No | Unreserved only |
  | `/` | Path segment | `/` | `/` | No | Unreserved only |
  | `;` | Path-style parameter | `;` | `;` | Yes | Unreserved only |
  | `?` | Form-style query | `?` | `&` | Yes | Unreserved only |
  | `&` | Query continuation | `&` | `&` | Yes | Unreserved only |

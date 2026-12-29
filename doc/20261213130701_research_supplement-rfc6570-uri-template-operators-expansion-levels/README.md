# Research Supplement: `RFC 6570` -- URI Template Operators, Value Modifiers & Expansion Levels

- **Batch**: `21513-b111` (`code-producer-seat`)
- **Track / Cells**: Track C (`C145`-`C147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes URI Template syntax, operator semantics, value modifiers, and the four conformance levels from [RFC 6570: URI Template](https://www.rfc-editor.org/info/rfc6570/) (March 2012, Gregorio et al.).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Four Conformance Levels

RFC 6570 organizes template features into four nested levels so APIs and clients can declare exact expressiveness:

1. **Level 1**: Simple string expansion (`{var}`), percent-encoding all characters outside the RFC 3986 unreserved set.
2. **Level 2**: Reserved string expansion (`{+var}`, preserving RFC 3986 reserved characters such as `/` and `:`) and fragment expansion (`{#var}`, prepending `#` when at least one variable is defined).
3. **Level 3**: Multiple-variable lists (`{x,hello,y}`) and structured URI operators: dot-prefixed labels (`{.var}`), path segments (`{/var}`), path-style parameters (`{;var}`), form-style query (`{?var}`), and query continuation (`{&var}`).
4. **Level 4**: Value modifiers -- **prefix length** (`{var:max-length}`, e.g., `{+path:6}` truncating `/foo/bar` to `/foo/b`) and **explode** (`*`, expanding lists or associative maps into separate operator-delimited entries such as `{+keys*}` -> `semi=;,dot=.,comma=,`).

### 2.2 Empty vs Undefined Variable Semantics

- **Undefined variables** are omitted completely (for example, `foo{#undef}` expands to `foo` with no `#` delimiter).
- **Empty string variables** are treated as defined (for example, `foo{#empty}` expands to `foo#`), preserving operator prefix semantics cleanly.
- **Label Expansion (`{.var}`)**: Because `.` is in the unreserved set, values containing dots emit multiple dot-separated labels cleanly.

## 3. Architecture & Operational Guardrails

| Hazard                                       | Root Cause                                                                                                                | Guardrail                                                                                                                               |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Path-traversal or unexpected slash injection | Using reserved expansion (`{+var}`) where simple segment expansion (`{var}` or `{/var}`) was intended                     | Use `{var}` / `{/var}` for untrusted path segments so `/` is percent-encoded; reserve `{+var}` strictly for trusted pre-validated paths |
| Broken query string concatenation            | Hand-building `?a={a}&b={b}` instead of `{?a,b}` leaves dangling `?` or empty keys when optional parameters are undefined | Use Level 3 `{?a,b}` or `{&c}` query operators so undefined parameters are omitted cleanly                                              |
| Client-server template level mismatch        | Publishing Level 4 `:n` or `*` templates to clients implementing only Level 1 `{id}` substitution                         | Document the required RFC 6570 conformance level (1--4) in API specifications                                                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6570: URI Template -- RFC Editor](https://www.rfc-editor.org/info/rfc6570/)

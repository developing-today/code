# Research Supplement: RFC 5229 -- Sieve Email Filtering: Variables Extension

- **Batch**: `21513-b500` (`code-producer-seat`, Track C `C664-C666`)
- **Primary Source**: K. Homme, _Sieve Email Filtering: Variables Extension_, IETF RFC 5229, Standards Track, January 2008, updates RFC 5228, updated by RFC 5173 ([RFC Editor](https://www.rfc-editor.org/info/rfc5229/)).
- **Related Standards**: RFC 5228 (Sieve Base Specification), RFC 5173 (Sieve Body Extension), RFC 5233 (Sieve Subaddress Extension).

## 1. Capability Identifier and Scope (Section 2)

RFC 5229 introduces mutable string variables and pattern-capture references to the Sieve mail filtering language (RFC 5228). Scripts using variables MUST declare the `"variables"` capability in `require`:

```sieve
require ["variables", "fileinto"];
```

## 2. String Interpolation Semantics (Section 3)

When `"variables"` is active, quoted strings, multi-line literals, and multi-line dot-stuffed strings are scanned for `${variable-name}` references:

- **Single-pass evaluation**: Substitution performs strictly **one pass** over a string; if a variable's value itself contains `${other}`, it is NOT recursively expanded.
- **Case-insensitive names**: Variable identifiers are case-insensitive (`${foo}` and `${FOO}` reference the same variable).
- **Unknown variables**: References to unset variables expand to the empty string `""`.
- **Illegal syntax**: Malformed references (e.g., containing invalid identifier characters) are left verbatim rather than raising an error.

### Match Variables (`${0}`, `${1}`, ...)

Numeric variable names reference substrings captured by the most recently evaluated successful `:matches` test:

- `${0}` holds the entire matched part of the source string.
- `${1}`, `${2}`, ... hold the substrings matched by each wildcard (`?` and `*`) in left-to-right order, using **non-greedy** (shortest-match) semantics.
- Out-of-range numeric indices expand to `""`; extra leading zeroes (e.g., `${01}`) are permitted and ignored.
- Interpreters MUST evaluate tests left-to-right and short-circuit boolean expressions so match variable state is deterministic.
- Match variables are read-only and cannot be assigned via `set`.

## 3. The `set` Action and Modifiers (Section 4)

The `set` action assigns a string value to a constant variable name (namespaces are disallowed unless another extension explicitly enables them) and supports optional case-insensitive modifiers applied before storage:

- `:lower` -- converts uppercase ASCII letters to lowercase.
- `:upper` -- converts lowercase ASCII letters to uppercase.
- `:lowerfirst` -- lowercases the first character if it is a letter, leaving the remainder unchanged.
- `:upperfirst` -- uppercases the first character if it is a letter, leaving the remainder unchanged.
- `:quotewildcard` -- escapes `?`, `*`, and `\` so the value can be safely interpolated into a `:matches` pattern.
- `:length` -- replaces the string with its decimal character length.

Example combining `:matches`, `set`, and `fileinto`:

```sieve
require ["variables", "fileinto"];

if header :matches "List-Id" "*<*.*" {
    set :lower "listname" "${2}";
    fileinto "INBOX.lists.${listname}";
}
```

## 4. `string` Test and Implementation Limits (Sections 5-6)

- **`string` test**: Evaluates match/relational tests directly against arbitrary variable-interpolated strings rather than message headers or envelope fields.
- **Minimum capacity**: Compliant implementations MUST support at least **128 distinct variables** per script execution and enforce bounded string sizes to prevent memory exhaustion.
- **Security note**: RFC 5229 cautions that Sieve is intended for mostly static mail routing and is not designed as a full adversarial spam/virus parser; when interpolating untrusted header captures into mailbox names, scripts should normalize/restrict values to avoid unexpected folder proliferation.

## 5. References

1. K. Homme, _RFC 5229: Sieve Email Filtering: Variables Extension_, January 2008: https://www.rfc-editor.org/info/rfc5229/
2. P. Guenther, T. Showalter (Eds.), _RFC 5228: Sieve: An Email Filtering Language_, January 2008: https://www.rfc-editor.org/info/rfc5228/

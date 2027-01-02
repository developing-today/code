# RFC 9804: Simple Public Key Infrastructure (SPKI) S-Expressions (B925-B927)

- **Primary Source**: [RFC 9804 -- Simple Public Key Infrastructure (SPKI) S-Expressions](https://www.rfc-editor.org/info/rfc9804/) (R. Rivest, D. Eastlake 3rd; Individual Submission, ART Area; June 2025; Informational; DOI `https://doi.org/10.17487/RFC9804`)
- **Batch / Track**: `21513-b699` / Track B (`B925-B927`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Data Model and Character Classes

An SPKI S-expression is recursively either a finite **octet-string** (including length `0`) or a finite **list** of simpler S-expressions enclosed in parentheses `(...)`. Outside verbatim octets and quoted strings, syntax uses US-ASCII (RFC 20) divided into:

- **Alphabetic**: `A-Z`, `a-z` (case-sensitive; `"abc" != "ABC"`)
- **Numeric**: `0-9`
- **Whitespace**: `SP`, `HTAB`, `VT` (`0x0B`), `FF` (`0x0C`), `CR`, `LF`
- **Pseudo-alphabetic (`simple-punc`)**: `- . / _ : * + =`
- **Reserved punctuation**: `( ) [ ] { } | # " & \`

## 2. Octet-String Representation Types and Display-Hints

| Form                   | Syntax                                                 | Rules                                                                                                                                                                                                           |
| ---------------------- | ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Verbatim               | `<decimal>:<raw-octets>`                               | No leading zeros on length (except `0:`); no whitespace; no escape processing                                                                                                                                   |
| Quoted-string          | `[<decimal>]"..."`                                     | C88 escapes (`\a \b \t \v \n \f \r \" \' \? \\`, `\ooo` 3 octal digits, `\xhh` 2 hex digits, backslash line-continuation ignoring `CR`/`LF`/`CRLF`/`LFCR`); length counts decoded octets with no NUL terminator |
| Token                  | `(ALPHA / simple-punc) *(ALPHA / DIGIT / simple-punc)` | Length `>= 1`; MUST NOT start with a digit; may begin with `simple-punc` including `:`                                                                                                                          |
| Hexadecimal            | `[<decimal>]#<hex>#`                                   | Even number of hex digits; arbitrary internal whitespace ignored                                                                                                                                                |
| Base-64 (octet-string) | `[<decimal>]\|<b64>\|`                                 | RFC 4648 base-64; trailing `=` padding MUST be emitted on output, MAY be omitted on input; internal whitespace ignored                                                                                          |

- **Display-Hints**: An optional `[<simple-string>]` prefix supplies a display media type (default `[application/octet-stream]` when omitted; UTF-8 RECOMMENDED for text). Display-hints MUST NOT be nested, and default hints are neither suppressed when present nor synthesized when absent.
- **Comparison**: RECOMMENDED equivalence checks both display-hint (falling back to the application or general default) and octet-string bytes.

## 3. Three S-Expression Representation Types

| Representation              | Support Level | Encoding Rule                                                                                                                                      |
| --------------------------- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Canonical (`c-sexp`)        | MUST support  | Every octet-string in verbatim mode; lists have zero whitespace between elements or parentheses; unique form for digital signatures                |
| Basic Transport (`b-sexp`)  | MUST support  | Either `c-sexp` directly or `{<base64(c-sexp)>}` enclosed in curly braces (distinct from `\|...\|` for octet-strings); internal whitespace ignored |
| Advanced Transport (`sexp`) | OPTIONAL      | Full syntax allowing tokens, quoted strings, hex, base-64, optional lengths, and whitespace                                                        |

## 4. Core ABNF (RFC 5234)

```abnf
c-sexp   = c-string / ("(" *c-sexp ")")
c-string = [ "[" verbatim "]" ] verbatim
b-sexp   = c-sexp / b-base-64
b-base-64 = "{" *whitespace *base-64-chars base-64-end "}"
```

## 5. In-Memory Array-Layout Tags and Security Notes

- **Array-Layout Tags** (each followed by a fixed `k`-octet length, `k` in `2..8`):
  - `0x01`: octet-string (`01 <len> <bytes>`)
  - `0x02`: octet-string with display-hint (`02 <len> 01 <hlen> <hint> 01 <dlen> <data>`)
  - `0x03`: start of list, terminated by `0x00` (`03 <len> <items...> 00`)
- **Security & IANA**: Canonical form (`c-sexp`) is required for deterministic signing and verification. Cross-application exchange of untyped octet-strings can alter default display-hint interpretation. No IANA actions.

## 6. Verification Checklist (Producer Static Audit)

- Confirm canonical encoder emits only verbatim strings with zero list whitespace and preserves explicit display-hints without synthesizing defaults.
- Verify basic transport decoder accepts both raw `c-sexp` and `{...}` base-64-wrapped `c-sexp` (including optional omitted `=` padding on input while emitting `=` on output).
- Verify token parser rejects leading digits and enforces whitespace separation before a following token, verbatim string, or length-prefixed encoding.

## 7. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Fields contract L54–L65 per `#4988`; Surface 4 GitHub Actions schedules L792–L912 matching 106/107 top-level `on.schedule` workflows across 202 `.github/workflows/*.yml` files at `fa7052e9f50c`, with `.github/workflows/tofu-cloudflare.yml` unregistered).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).

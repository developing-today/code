# RFC 9804: Simple Public Key Infrastructure (SPKI) S-Expressions

- **Status:** Informational (June 2025)
- **Authors:** R. Rivest, D. Eastlake 3rd (Individual Submission, ART Area)
- **Historical Context:** Modernized specification of `draft-rivest-sexp-00.txt` (1997) for SPKI/SDSI (RFC 2692, RFC 2693); actively used by GnuPG/Libgcrypt and RNP
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9804/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Data Model and Design Goals

An SPKI S-expression is recursively defined as either:

- an **octet-string** (a finite sequence of zero or more 8-bit octets), optionally preceded by a single **display-hint** octet-string in square brackets (`[hint]string`), or
- a **list** of zero or more S-expressions enclosed in parentheses (`(...)`).

Design goals: generality, human readability, economy, transportability over imperfect channels, flexibility, unique canonicalization for digital signatures, and efficient in-memory representation.

## 2. Character Set (Non-Verbatim Encodings)

Outside verbatim octet-strings (which allow arbitrary octets), encodings use US-ASCII (RFC 20):

- **Alphabetic:** `A-Z`, `a-z`
- **Numeric:** `0-9`
- **Whitespace:** SP (`0x20`), HTAB (`0x09`), VTAB (`0x0B`), FF (`0x0C`), CR (`0x0D`), LF (`0x0A`)
- **Pseudo-alphabetic punctuation (valid in tokens):** `- . / _ : * + =`
- **Reserved punctuation:** `( ) [ ] { } | # " & \`

## 3. Octet-String Representation Forms

| Form          | Syntax                                | Rules                                                                                                                                                                                                                 |
| ------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Verbatim      | `<decimal>:<raw-octets>`              | No leading zeros on length (except `0:`); no whitespace; no escape interpretation.                                                                                                                                    |
| Quoted-string | `[<decimal>]"<printable-or-escaped>"` | Optional length is decoded byte count; C88 escapes (`\a`, `\b`, `\t`, `\v`, `\n`, `\f`, `\r`, `\"`, `\'`, `\?`, `\\`, 3-digit octal `\ooo`, 2-digit hex `\xhh`, plus `\CR`/`\LF`/`\CRLF`/`\LFCR` line continuations). |
| Token         | `<ALPHA                               | simple-punc><ALPHA                                                                                                                                                                                                    | DIGIT | simple-punc>*` | Length >= 1; cannot begin with a digit; case-sensitive. |
| Hexadecimal   | `[<decimal>]#<hex-digits>#`           | Even number of hex digits required; internal whitespace ignored.                                                                                                                                                      |
| Base-64       | `[<decimal>]\|<base64>\|`             | RFC 4648 Base64; padding `=` **MUST** be emitted on output, **MAY** be omitted on input; internal whitespace ignored.                                                                                                 |

### Display-Hints and Comparison

- A display-hint `[simple-string]` describes how to display an octet-string (e.g., `["text/plain; charset=utf-8"]`); display-hints cannot be nested.
- UTF-8 (RFC 3629) is **RECOMMENDED** for text octet-strings.
- Default display-hint when unspecified by the application is `[application/octet-stream]`.
- Comparison is case-sensitive and **RECOMMENDED** to match both display-hint and octet-string bytes.

## 4. Representation Levels and Conformance

1. **Canonical Representation (MUST support):** Every octet-string uses verbatim encoding and lists have zero whitespace between elements or parentheses (`(6:issuer3:bob)`). Uniquely defined for digital signatures.
2. **Basic Transport Representation (MUST support):** Either the canonical representation directly or the Base-64 encoding of the canonical representation wrapped in curly braces (`{...}`, distinct from octet-string `|...|`).
3. **Advanced Transport Representation (OPTIONAL):** Permits tokens, quoted-strings, hex, Base-64 octet-strings, optional lengths, and whitespace for human I/O and debugging.

## 5. Canonical and Basic Transport ABNF (RFC 5234)

```abnf
c-sexp    = c-string / ("(" *c-sexp ")")
c-string  = [ "[" verbatim "]" ] verbatim
b-sexp    = c-sexp / b-base-64
b-base-64 = "{" *whitespace *base-64-chars base-64-end "}"
```

## 6. In-Memory Layouts and Security Considerations

- RFC 9804 sketches two in-memory layouts: pointer-based **list-structure** and contiguous **array-layout** using 1-octet type tags (`0x01` octet-string, `0x02` octet-string with display-hint, `0x03` start of list, `0x00` end of list) plus fixed `k`-octet lengths (`k` in `2..8`).
- **Digital Signatures:** Always sign and verify over the **canonical** representation so encoding variations cannot cause signature mismatches or malleability.
- **Cross-Application Default Hints:** Untyped octet-strings moved between applications with different default display-hints may be misinterpreted.
- **IANA:** No IANA actions.

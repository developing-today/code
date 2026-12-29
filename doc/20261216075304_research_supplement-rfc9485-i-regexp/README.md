# RFC 9485: I-Regexp (Interoperable Regular Expression Format)

- **Batch**: `21513-b241` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C319`-`C321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Design Goals

RFC 9485 ("I-Regexp: An Interoperable Regular Expression Format", C. Bormann and T. Bray, October 2023) defines a deliberately constrained regular expression dialect whose sole function is returning a Boolean match result across heterogeneous regex engines (ECMAScript, PCRE, RE2, Python, Ruby, Go, Rust). It was standardized alongside RFC 9535 (JSONPath `match()` and `search()` filter functions) and is also suitable for data-model specifications such as YANG, JSON Schema, and CDDL.

## 2. Grammar and Unicode Requirements

I-Regexp is defined by a formal ABNF grammar over **Unicode scalar values** (derived from XSD regular expressions, W3C XML Schema Part 2):

```abnf
i-regexp = branch *( "|" branch )
branch   = *piece
piece    = atom [ quantifier ]
```

### Mandatory Capabilities

- **Full Unicode repertoire**: Implementations MUST NOT restrict matching to 7-bit ASCII or 8-bit byte encodings.
- **Unicode General Categories**: Character class property escapes (`\p{...}` and `\P{...}`, such as `\p{Nd}` or `\p{L}`) MUST be supported.
- **Implicit full-string matching (XSD semantics)**: An I-Regexp tests whether the entire character sequence matches the pattern; `^` and `$` are **ordinary literal characters**, not anchors.
- **Dot (`.`) semantics**: Outside character classes, `.` matches any Unicode scalar value except `\n` (U+000A) and `\r` (U+000D).
- **Empty negated class forbidden**: `[^]` is explicitly disallowed by the grammar constraints.

## 3. Deliberate Omissions for Portability and Safety

To eliminate cross-engine semantic drift and reduce catastrophic backtracking risk, RFC 9485 excludes:

| Omitted Feature                                              | Rationale                                                                                                                                                     |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Capture groups, backreferences, lookahead/lookbehind         | Boolean-only matching does not need submatch extraction; backreferences break linear-time automata engines (such as RE2).                                     |
| Multi-character escapes (`\d`, `\D`, `\w`, `\W`, `\s`, `\S`) | Definitions diverge widely across engines (ASCII-only vs. full Unicode digits/word/whitespace); replace with explicit classes such as `[0-9]` or `[ \t\n\r]`. |
| Character class subtraction                                  | Present in XSD regexps, absent in most mainstream parsing-regexp libraries.                                                                                   |
| Unicode blocks (`\p{IsBasicLatin}`, etc.)                    | Poorly and inconsistently supported across standard libraries compared to General Categories.                                                                 |
| Explicit anchors (`^`, `$`, `\A`, `\z`, `\b`)                | Implicit full-string matching removes anchor dialect ambiguity.                                                                                               |

## 4. Deterministic Translation to Host Regex Engines

RFC 9485 Section 5 specifies exact mechanical rewrites for compiling a validated I-Regexp into host engines:

- **ECMAScript (ES6+)**: Replace every unescaped `.` outside character classes with `[^\n\r]`, wrap the pattern in `^(?:` and `)$`, and compile with the Unicode `u` flag.
- **PCRE / RE2 / Ruby**: Replace every unescaped `.` outside character classes with `[^\n\r]` (or `[^\r\n]`) and wrap the pattern in `\A(?:` and `)\z` so trailing newlines do not falsely match `$`.
- **RFC 9535 JSONPath Integration**: Invalid I-Regexp patterns passed to JSONPath `match()` or `search()` evaluate to `LogicalFalse` rather than raising an unhandled engine-specific syntax error.
- **Resource Limits (Section 8)**: Implementations may enforce bounds on pattern length, quantifier range limits, and group nesting depth to guard against DoS inputs.

## 5. Sources

- RFC 9485: I-Regexp: An Interoperable Regular Expression Format: https://www.rfc-editor.org/info/rfc9485/
- IETF Datatracker Draft Archive (`draft-ietf-jsonpath-iregexp-08`): https://datatracker.ietf.org/doc/draft-ietf-jsonpath-iregexp/08/
  | Omitted Feature | Rationale |
  | --- | --- |
  | Capture groups, backreferences, lookahead/lookbehind | Boolean-only matching does not need submatch extraction; backreferences break linear-time automata engines (such as RE2). |
  | Character class subtraction | Present in XSD regexps, absent in most mainstream parsing-regexp libraries. |
  | Unicode blocks (`\p{IsBasicLatin}`, etc.) | Poorly and inconsistently supported across standard libraries compared to General Categories. |
  | Explicit anchors (`^`, `$`, `\A`, `\z`, `\b`) | Implicit full-string matching removes anchor dialect ambiguity. |

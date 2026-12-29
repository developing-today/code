# RFC 9682: Updates to the Concise Data Definition Language (CDDL) Grammar

## Metadata

- **RFC**: [RFC 9682](https://www.rfc-editor.org/info/rfc9682/)
- **Title**: Updates to the Concise Data Definition Language (CDDL) Grammar
- **Status**: Proposed Standard (Internet Standards Track)
- **Updates**: RFC 8610 (Concise Data Definition Language)
- **Published**: November 2024
- **Author**: C. Bormann
- **Working Group**: Concise Binary Object Representation Maintenance and Extensions (CBOR), Applications and Real-Time Area (ART)
- **DOI**: `https://doi.org/10.17487/RFC9682`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Compatibility

RFC 9682 updates RFC 8610 by resolving verified errata reports (Errata IDs 6278, 6526, 6527, 6543, and 6575) and introducing targeted ABNF (STD 68 / RFC 5234, RFC 7405) enhancements to the Concise Data Definition Language (CDDL) grammar used to describe CBOR and JSON data models. The normative collected ABNF in Appendix A (Figure 11) of RFC 9682 completely replaces Appendix B of RFC 8610.

- **Backward Compatibility**: All CDDL files valid under RFC 8610 remain valid under RFC 9682.
- **Forward Compatibility**: CDDL specifications using the new `\u{hex}` escape form, empty data models, or non-literal `#6.<type>` / `#7.<type>` head numbers may not parse on un-updated RFC 8610 implementations.

## 2. String Literal and Comment Grammar Fixes (Section 2)

### 2.1 Strict Escape Sequences and `\u{hex}` Support (Erratum ID 6527)

RFC 8610's permissive `SESC = "\" (%x20-7E / %x80-10FFFD)` allowed arbitrary backslash escapes while failing to specify JSON-style `\uXXXX` and `\uHHHH\uLLLL` surrogate-pair escapes. RFC 9682 replaces `SESC` with a strict escape grammar that supports standard JSON escapes (`\"`, `\/`, `\\`, `\b`, `\f`, `\n`, `\r`, `\t`), JSON UTF-16-style `\uXXXX` / `\uHHHH\uLLLL` escapes, and direct Unicode scalar hexadecimal escapes `\u{hex}` (allowing optional leading zeros):

```abnf
SESC = "\" ( %x22 / "/" / "\" /                ; \" \/ \\
             %x62 / %x66 / %x6E / %x72 / %x74 / ; \b \f \n \r \t
             (%x75 hexchar) )                  ; \uXXXX or \u{hex}
hexchar = "{" (1*"0" [ hexscalar ] / hexscalar) "}" /
          non-surrogate /
          (high-surrogate "\" %x75 low-surrogate)
non-surrogate = ((DIGIT / "A"/"B"/"C" / "E"/"F") 3HEXDIG) /
                ("D" %x30-37 2HEXDIG )
high-surrogate = "D" ("8"/"9"/"A"/"B") 2HEXDIG
low-surrogate = "D" ("C"/"D"/"E"/"F") 2HEXDIG
hexscalar = "10" 4HEXDIG / HEXDIG1 4HEXDIG
          / non-surrogate / 1*3HEXDIG
HEXDIG1 = DIGIT1 / "A" / "B" / "C" / "D" / "E" / "F"
```

Note: ABNF string literals like `"A"` are case-insensitive; `%x62` etc. are used instead of `%s"b"` for maximum ABNF tool compatibility. Because `SESC` no longer matches `\'`, `BCHAR` explicitly adds `"\'"` so single quotes remain escapable in byte string literals.

### 2.2 Consistent Non-ASCII and Control Character Rules (Erratum ID 6278)

RFC 8610 inconsistently allowed `U+007F` (DEL), C1 control characters (`U+0080..U+009F`), and UTF-16 surrogate code points (`U+D800..U+DFFF`) in `BCHAR` and `PCHAR`. RFC 9682 unifies `SCHAR`, `BCHAR`, and `PCHAR` using a shared `NONASCII` production that excludes `U+007F..U+009F` and `U+D800..U+DFFF`:

```abnf
SCHAR = %x20-21 / %x23-5B / %x5D-7E / NONASCII / SESC
BCHAR = %x20-26 / %x28-5B / %x5D-7E / NONASCII / SESC / "\'" / CRLF
PCHAR = %x20-7E / NONASCII
NONASCII = %xA0-D7FF / %xE000-10FFFD
```

### 2.3 Qualified Byte Strings and Backslash Escaping (Errata IDs 6526 and 6543)

- **Erratum 6526**: Restores backslashes lost during RFC 8610 Appendix G.2 publication.
- **Erratum 6543 (Appendix B)**: Rather than splitting qualified (`h'...'`, `b64'...'`) and text (`'...'`) byte strings at the syntactic ABNF level (which would create apostrophe-in-comment ambiguity under `WS`), RFC 9682 keeps a single `bytes = [bsqual] %x27 *BCHAR %x27` syntax rule and delegates base16/base64 decoding and comment stripping to a post-syntax semantic step. Single quotes inside qualified byte strings must be escaped (`\'`) or written as `%x27` when pasting ABNF.
- **Equivalence Example (Section 2.2)**: Text literals `"D\u{6f}mino's \u{1F073} + \u{2318}"` and `"Domino's \uD83C\uDC73 + \u2318"` and byte literals `'D\u{6f}mino\u{27}s \u{1F073} + \u{2318}'` and `'Domino\'s \uD83C\uDC73 + \u2318'` all yield the identical 19-byte UTF-8 sequence `446f6d696e6f277320f09f81b3202b20e28c98` (CBOR `text(19)` vs. `bytes(19)`).

## 3. Enabling Grammar Extensions (Section 3)

### 3.1 Empty Data Models (Section 3.1)

RFC 8610 required at least one rule (`cddl = S 1*(rule S)`). To support CDDL modules where directives supply all rules, RFC 9682 relaxes the top-level syntax to allow zero rules and shifts the non-empty start-rule requirement to a post-directive semantic constraint:

```abnf
cddl = S *(rule S)
```

### 3.2 Non-Literal Tag Numbers and Simple Values (Section 3.2)

RFC 8610 restricted `#6.<uint>(type)` tag numbers and `#7.<uint>` simple values to single integer literals, preventing specifications like RFC 9277 from expressing tag ranges (e.g., `1668546817..1668612095` / `0x63740101..0x6374FFFF`). RFC 9682 introduces `head-number`:

```abnf
type2 =/ "#" "6" ["." head-number] "(" S type S ")"
       / "#" "7" ["." head-number]
head-number = uint / ("<" type ">")
```

- **For `#6` (CBOR Tags)**: `head-number` denotes the tag number (or a CDDL `type` constraining valid tag numbers, such as `ct-tag<content> = #6.<ct-tag-number>(content)`).
- **For `#7` (Simple Values and Floats)**: Inclusive ranges `0..23` and `32..255` denote CBOR simple values (values `24..31` are unassigned as simple values per STD 94 / RFC 8949 Section 3.3). Inclusive range `24..31` denotes CBOR additional information (for example, `#7.25` or `#7.<25>` is `float16`).
- **Disambiguation**: Reusing `<...>` after `.` is unambiguous with generic parameter/argument lists, which only appear immediately after a rule identifier (`id`). Note (Erratum 6575): for `#6` and `#7`, the value after `.` is the argument value rather than raw CBOR additional information (except `#7.24..31`).

## 4. Security and IANA Considerations

- **Security (Section 4)**: Inherits RFC 8610 Section 5 security considerations. Mixed environments running both pre-RFC 9682 and RFC 9682 CDDL toolchains risk parser-differential attacks during transition, particularly on string escapes. Implementations using CDDL models operationally MUST verify model provenance, authenticity, and integrity, and developers SHOULD treat CDDL models with the same care as source code.
- **IANA Considerations (Section 5)**: None (no IANA actions).

## 5. Conformance Checklist

- [ ] Parser accepts Appendix A (Figure 11) collected ABNF, including `cddl = S *(rule S)` with post-directive semantic validation of at least one rule.
- [ ] String lexer validates strict `SESC` escapes (`\"`, `\/`, `\\`, `\b`, `\f`, `\n`, `\r`, `\t`, `\uXXXX`, `\uHHHH\uLLLL`, and `\u{hex}` with optional leading zeros) and allows `\'` in `BCHAR`.
- [ ] `SCHAR`, `BCHAR`, and `PCHAR` reject `U+007F..U+009F` and UTF-16 surrogates `U+D800..U+DFFF` via `NONASCII`.
- [ ] Qualified byte strings (`h'...'`, `b64'...'`) parse through `BCHAR` first and apply hex/base64 + comment semantics in a second pass.
- [ ] Tag and simple value productions accept `#6.<type>(content)` and `#7.<type>` via `head-number = uint / ("<" type ">")`.

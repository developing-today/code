# RFC 9839: Unicode Character Repertoire Subsets

- **Document:** RFC 9839 (Proposed Standard, Internet Standards Track, IETF Individual Submission, ART Area)
- **Authors:** T. Bray (Textuality Services), P. Hoffman (ICANN)
- **Published:** August 2025
- **DOI:** `10.17487/RFC9839`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9839/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9839 defines three named, increasingly restrictive subsets of the Unicode codespace (`U+0000` through `U+10FFFF`, 1,114,112 code points across 17 planes of 65,536 code points each) so protocol and data-format specifications can exclude code points that cannot represent interoperable text without forbidding unassigned code points that future Unicode versions may allocate.

Key design boundaries:

- **Target audience:** Authors and implementors of protocols and data formats (JSON, I-JSON, CBOR, YAML, XML) who want a stable, concise cross-reference target for text fields.
- **Not a full UI/identifier profile:** RFC 9839 addresses interoperable code point interchange only. Language tagging, bidirectional rendering, normalization, confusables, and human-facing identifiers remain the province of IDN, PRECIS (RFC 8264 `IdentifierClass` and `FreeformClass`), and W3C internationalization specifications.
- **Encoding mandate:** Per BCP 18 (RFC 2277), IETF protocols MUST be able to use UTF-8 (RFC 3629), which is the standard single encoding form for JSON, YAML, CBOR, and XML.
- **Private-use code points:** Defined as assigned characters by Unicode Definition D49; RFC 9839 does NOT classify private-use code points as problematic because cooperating parties may assign them by private agreement.

## 2. Classification of Problematic Code Points

Unicode Definition D10a defines seven code point types. RFC 9839 designates three non-character or obsolete subsets as **problematic**:

| Category                   | Code Point Range(s)                                                | Count | Interoperability Impact                                                                                                                   |
| -------------------------- | ------------------------------------------------------------------ | ----- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Surrogates                 | `U+D800`..`U+DFFF`                                                 | 2,048 | Valid only as UTF-16 high/low pairs; meaningless and forbidden in UTF-8 (Unicode Section 3.9.3); triggers unpredictable library failures. |
| Legacy C0 Controls         | `U+0000`..`U+0008`, `U+000B`, `U+000C`, `U+000E`..`U+001F`         | 29    | Obsolete control codes frequently injected by programming bugs (e.g., NUL `U+0000`).                                                      |
| DEL and C1 Controls        | `U+007F`, `U+0080`..`U+009F`                                       | 33    | Legacy pre-Unicode control codes lacking interoperable semantics.                                                                         |
| Noncharacters (BMP block)  | `U+FDD0`..`U+FDEF`                                                 | 32    | Permanently reserved for internal use; not for open interchange.                                                                          |
| Noncharacters (Plane ends) | `U+nFFFE`, `U+nFFFF` for planes `n = 0..16` (`U+FFFE`..`U+10FFFF`) | 34    | Last two code points of every Unicode plane; permanently noncharacters.                                                                   |

### 2.1 Useful Controls Retained

Three C0 control codes are explicitly classified as **useful controls** and retained in all three subsets:

- `U+0009` (CHARACTER TABULATION / tab)
- `U+000A` (LINE FEED / newline)
- `U+000D` (CARRIAGE RETURN)

## 3. Handling Problematic Input

Implementations receiving untrusted input (for example, JSON per RFC 8259, which permits escaped surrogates, NUL, C1 controls, and noncharacters such as `{"example": "\u0000\u0089\uDEAD\uD9BF\uDFFF"}`) cannot assume upstream producers emitted well-formed UTF-8.

Recommended remediation strategies (aligned with RFC 9413 and Unicode Section 3.2):

1. **Reject** input containing disallowed code points with an explicit error.
2. **Replace** each problematic code point or ill-formed byte sequence with `U+FFFD` (REPLACEMENT CHARACTER).
3. **Never silently delete** ill-formed sequences, as silent deletion is a known security vulnerability (e.g., bypassing filters or concatenating adjacent tokens).

## 4. Normative Subsets (ABNF per RFC 5234)

RFC 9839 defines three nested subsets (`Unicode Assignables` is a proper subset of `XML Characters`, which is a proper subset of `Unicode Scalars`):

### 4.1 Unicode Scalars

Matches Unicode Definition D76 (all code points except surrogates). Default subset for CBOR (RFC 8949); still permits legacy controls and noncharacters.

```abnf
unicode-scalar = %x0-D7FF /      ; exclude surrogates
                 %xE000-10FFFF
```

### 4.2 XML Characters

Matches the XML 1.0 (Fifth Edition) `Char` production. Excludes surrogates, legacy C0 controls, and BMP plane-end noncharacters `U+FFFE` and `U+FFFF`, while retaining `U+007F`, C1 controls (`U+0080`..`U+009F`), `U+FDD0`..`U+FDEF`, and astral noncharacters.

```abnf
xml-character = %x9 / %xA / %xD /    ; useful controls
                %x20-D7FF /          ; exclude surrogates
                %xE000-FFFD /        ; exclude FFFE and FFFF nonchars
                %x10000-10FFFF
```

### 4.3 Unicode Assignables

Excludes every problematic code point (all surrogates, all legacy C0/C1 controls and DEL, `U+FDD0`..`U+FDEF`, and all 34 plane-end noncharacters), leaving all useful controls, currently assigned non-control characters, and future-assignable code points.

```abnf
unicode-assignable = %x9 / %xA / %xD /      ; useful controls
                     %x20-7E /              ; exclude C1 controls and DEL
                     %xA0-D7FF /            ; exclude surrogates
                     %xE000-FDCF /          ; exclude FDD0-FDEF nonchars
                     %xFDF0-FFFD /          ; exclude FFFE and FFFF nonchars
                     %x10000-1FFFD /
                     %x20000-2FFFD /
                     %x30000-3FFFD /
                     %x40000-4FFFD /
                     %x50000-5FFFD /
                     %x60000-6FFFD /
                     %x70000-7FFFD /
                     %x80000-8FFFD /
                     %x90000-9FFFD /
                     %xA0000-AFFFD /
                     %xB0000-BFFFD /
                     %xC0000-CFFFD /
                     %xD0000-DFFFD /
                     %xE0000-EFFFD /
                     %xF0000-FFFFD /
                     %x100000-10FFFD
```

## 5. Applying Subsets to Packaging Formats

- Subset constraints apply to the **decoded data content** (abstract sequence of Unicode code points), not merely the serialized wire syntax.
- Escaping mechanisms (such as JSON `\uXXXX` escapes or UTF-16 surrogate pairs) cannot circumvent a subset restriction: a syntactically valid JSON string decoding to `U+0000`, `U+DEAD`, or `U+7FFFF` still violates a `Unicode Assignables` constraint.
- Protocols using JSON, I-JSON, CBOR, YAML, or XML should explicitly state which RFC 9839 subset governs object member names and string values.

## 6. Security and IANA Considerations

- **Security:** References Unicode TR36 (_Unicode Security Considerations_), TR55 (_Unicode Source Code Handling_), and RFC 8264 Section 12. Adopting progressively tighter subsets reduces exposure to parser differentials, ill-formed UTF-8 injection, and display-deception exploits; `Unicode Assignables` eliminates all problematic code point classes defined in Section 2.2.
- **IANA:** RFC 9839 defines no IANA actions.

## 7. Implementation Checklist

1. Validate decoded string values and map keys against the chosen subset predicate (`is_unicode_scalar`, `is_xml_character`, or `is_unicode_assignable`) after unescaping.
2. Enforce explicit reject-or-replace (`U+FFFD`) error handling; forbid silent stripping of disallowed code points.
3. Add unit tests covering boundary values: `U+0000`, `U+0008`, `U+0009`, `U+000A`, `U+000D`, `U+001F`, `U+0020`, `U+007E`, `U+007F`, `U+009F`, `U+00A0`, `U+D7FF`, `U+D800`, `U+DFFF`, `U+E000`, `U+FDCF`, `U+FDD0`, `U+FDEF`, `U+FDF0`, `U+FFFD`, `U+FFFE`, `U+FFFF`, `U+10000`, `U+1FFFD`, `U+1FFFE`, and `U+10FFFD`..`U+10FFFF`.

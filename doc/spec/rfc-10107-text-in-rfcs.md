# RFC 10107: Text in RFCs

- **Status:** Informational (December 2026)
- **Author:** P. Hoffman (Editorial Stream)
- **Obsoletes:** RFC 7997
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc10107/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10107 obsoletes RFC 7997 and updates the Editorial Stream rules governing character encoding, non-ASCII Unicode text, normalization, and notation in RFCs. It expands permissible Unicode usage so authors can include any displayable UTF-8 text where readers can clearly interpret the characters as intended, while preserving English as the language of the RFC Series and ensuring unambiguous technical readability.

## 2. Encoding, Language, and Normalization Rules

- **Document Language:** RFCs remain written in English.
- **Character Encoding:** All RFCs use UTF-8 encoding per STD 63 (RFC 3629).
- **Unicode Normalization:** Unicode text in RFCs uses Normalization Form C (NFC) unless a technical protocol example explicitly requires a non-NFC sequence (in which case the exact code points must be called out unambiguously).
- **Displayable UTF-8 Scope:** Any displayable UTF-8 character is permitted whenever readers can interpret it as intended (removing the narrower script-specific restrictions of RFC 7997).

## 3. Notation for Non-ASCII Characters and Examples

- **U+ Code Point Notation:** When non-ASCII characters (or characters whose visual appearance could be confused with another character, such as homoglyphs, whitespace variants, or color/emoji examples) appear in technical specifications or examples, authors should identify them using `U+` notation per BCP 137 (RFC 5137) together with their official Unicode character names.
- **Unambiguous Rendering:** Authors must not rely on glyph appearance or color rendering alone when exact byte or code-point semantics matter to implementers.

## 4. Author Names and Non-Latin Scripts

- Authors whose names are written in non-Latin scripts may include their native-script name in the RFC header and author address block, accompanied by a Latin-script alternate so indexing, citation, and ASCII-oriented tooling remain unambiguous.

## 5. Conformance Checklist

1. Encode RFC source and output text in UTF-8 (STD 63) normalized to NFC.
2. Annotate technical non-ASCII or visually confusable examples with BCP 137 `U+` code points and official Unicode character names.
3. Provide Latin-script alternates alongside non-Latin author names.
4. Keep normative prose in English and avoid relying on glyph-only or color-only distinctions.

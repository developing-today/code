# Research Supplement: RFC 5234 (STD 68) -- Augmented BNF for Syntax Specifications (ABNF)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b289` / `offset-producer-seat` / Track C (`C382`-`C384`)
- **Primary Source**: [RFC 5234: Augmented BNF for Syntax Specifications: ABNF](https://www.rfc-editor.org/info/rfc5234/)

## 1. Core Grammar Rules and Case-Sensitivity Semantics

RFC 5234 (STD 68, January 2008; supersedes RFC 4234/2234/733; updated by RFC 7405) defines Augmented Backus-Naur Form (ABNF), the canonical metalanguage for IETF protocol and format grammars:

- **Default Case-Insensitive US-ASCII Strings**: Quoted string literals in RFC 5234 are **case-insensitive** and drawn from US-ASCII (`"aBc"` matches `"abc"`, `"ABC"`, or `"aBc"`).
- **Case-Sensitive Literals (RFC 7405 Update)**: Prior to RFC 7405, case-sensitive literals had to be spelled via explicit numeric octets (for example, `%d97.66.99` for `"aBc"`). RFC 7405 introduced explicit `%s"..."` (case-sensitive) and `%i"..."` (explicitly case-insensitive) prefixes.
- **Incremental Alternatives (`=/`)**: Specifications can extend an existing rule without redefining it by writing `Rule1 =/ Rule2` (for example, `ruleset = alt1 / alt2` followed later by `ruleset =/ alt3`), a pattern heavily used by IETF extension RFCs.
- **Core Rules (Appendix B.1)**: RFC 5234 standardizes baseline 7-bit ASCII terminal rules (such as `ALPHA`, `DIGIT`, `HEXDIG`, `DQUOTE`, `SP`, `HTAB`, `WSP`, `CRLF`, `VCHAR`, `OCTET`) so protocol grammars share unambiguous whitespace and octet definitions without redefining them per document.

## 2. Spec-Gen and Parser-Implementation Implications

- **Prevent silent case-sensitivity bugs**: When translating an IETF RFC grammar into a parser or validator, always check whether the RFC cites RFC 5234 alone (quoted strings match case-insensitively) or includes RFC 7405 `%s"..."` markers.
- **Track `=/` extensions across RFCs**: When implementing an extensible protocol, collect every incremental alternative (`=/`) from updating RFCs before generating lexer/parser tables.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the RFC Editor URL resolves and matches RFC 5234 / RFC 7405 semantics above.

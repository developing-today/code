# RFC 9682: Updates to the Concise Data Definition Language (CDDL) Grammar

- **Track / Cells**: Track C (`C355`-`C357`)
- **Batch**: `21513-b268`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

**RFC 9682** (_Updates to the Concise Data Definition Language (CDDL) Grammar_, Proposed Standard, November 2024, C. Bormann) formally updates **RFC 8610** to resolve accumulated ABNF errata and introduce two small, high-leverage grammar extensions often referred to as the "CDDL 1.1" milestone.

All changes in RFC 9682 are **backward compatible** (every valid RFC 8610 CDDL document remains valid under RFC 9682), though not necessarily forward compatible with un-updated RFC 8610 parsers.

## 1. String Literal Grammar Fixes (Errata Consolidation)

RFC 9682 consolidates and resolves four RFC 8610 errata reports affecting text and byte string literals:

- **Erratum ID 6527 (Text String Literals)** and **Erratum ID 6278 (Consistent String Literals)**: Harmonize escape sequences and allowed characters across CDDL text string literals and byte string literals so lexer rules behave consistently and align more closely with CBOR Extended Diagnostic Notation (EDN), while preserving comment distinctions (CDDL uses `;` end-of-line comments, whereas EDN uses `/` inline and `#` end-of-line comments).
- **Erratum ID 6526** and **Erratum ID 6543**: Close edge-case ambiguities in the collected ABNF without requiring separate ad-hoc patches once the unified string literal grammar is applied.

## 2. Enabling Grammar Extensions

Beyond errata fixes, RFC 9682 adds two targeted grammar updates that unblock larger multi-file CDDL specifications and CDDL 2.0 module tooling (`draft-ietf-cbor-cddl-modules`):

1. **Empty Data Models (Section 3.1)**:
   - Under RFC 8610, a CDDL file had to contain at least one rule. RFC 9682 permits **empty CDDL data models** (files containing only whitespace, comments, or future module directives), enabling directive-only or composition-only files in modular CDDL 2.0 pipelines.
2. **Non-Literal Tag Numbers and Simple Values (Section 3.2)**:
   - RFC 8610 restricted `#6.<tag>(type)` tag numbers and `#7.<simple>` simple values to literal unsigned integers.
   - RFC 9682 generalizes the grammar so tag numbers and simple values can be expressed using **non-literal CDDL expressions / rule references** (for example, referencing a named constant or a constrained range of tag numbers), reducing duplication when modeling registries of CBOR tags or simple values.

## Security and Tooling Considerations

- **Treat CDDL Models as Source Code**: RFC 9682 explicitly advises developers to treat CDDL schemas with the same care and review discipline as executable source code, since models are ingested by code generators and validation pipelines in development environments.
- **Parser Migration**: Toolchains implementing RFC 8610 should update their ABNF grammar tables from Appendix A of RFC 9682 before ingesting newer IETF specifications that rely on empty data models or non-literal tag/simple-value expressions.

## Primary Sources

- [RFC 9682: Updates to the Concise Data Definition Language (CDDL) Grammar](https://www.rfc-editor.org/info/rfc9682/)
- [CDDL 2.0 and Beyond Draft Plan (draft-bormann-cbor-cddl-2-draft)](https://datatracker.ietf.org/doc/draft-bormann-cbor-cddl-2-draft/)
  **RFC 9682** (_Updates to the Concise Data Definition Language (CDDL) Grammar_, Proposed Standard, November 2024, C. Bormann) formally updates **RFC 8610** to resolve accumulated ABNF errata and introduce two small, high-leverage grammar extensions often referred to as the "CDDL 1.1" milestone.

# IETF RFC 4466: Collected Extensions to IMAP4 ABNF

- **Primary Source**: [IETF RFC 4466](https://www.rfc-editor.org/info/rfc4466/) -- _Collected Extensions to IMAP4 ABNF_, A. Melnikov, C. Daboo (April 2006, Proposed Standard; updates RFC 2088, RFC 2342, RFC 3501, RFC 3502, RFC 3516; updated by RFC 6237, RFC 7377)
- **Batch / Track**: `21513-b618` / Track E (`E817-E819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

As IMAP4rev1 (RFC 3501) accumulated independent extensions, separate specifications patched the base ABNF grammar in ways that were difficult or impossible to compose when a single command needed parameters from two extensions simultaneously. RFC 4466 rolls up and generalizes those grammar extension points into one coherent RFC 4234-conformant ABNF specification while incorporating errata to RFC 3501 and rewriting the RFC 2342 namespace ABNF. Importantly, RFC 4466 defines **no semantic changes on the wire** and introduces no new IMAP capability name of its own; individual extensions advertise their own capabilities and plug into the RFC 4466 grammar hooks.

## 2. Core Grammar Extension Points

RFC 4466 establishes uniform, composable extension hooks across major IMAP commands:

1. **Extended `SELECT` / `EXAMINE` / `CREATE` / `RENAME`**:
   - Adds optional trailing parenthesized parameter lists (for example, `a SELECT INBOX (ANNOTATE)`).
   - Individual parameters appear in arbitrary order; each parameter may take an optional value (atom, string, or list). If a parameter value is present, it is enclosed in parentheses unless it is a mandatory value that can always be represented as a number or sequence-set.
2. **Extended `FETCH` / `UID FETCH` and `STORE` / `UID STORE`**:
   - Defines extensible attribute/value modifier lists so extensions (such as `CONDSTORE`) can attach modifiers without conflicting with each other's syntax.
3. **Extended `SEARCH` (`ESEARCH`) and `APPEND`**:
   - Standardizes extended search return options and the `ESEARCH` response structure (carrying an optional tag correlator and `UID` indicator), later extended for multimailbox search by RFC 6237 and RFC 7377 and incorporated into IMAP4rev2.
   - Updates `APPEND` syntax (aligned with `MULTIAPPEND` RFC 3502 and `BINARY` RFC 3516) to permit extensible message data items.
4. **Strict Unknown-Extension Rejection**:
   - Any parameter, modifier, or option not defined by an extension supported by the server MUST be rejected with a `BAD` response.

## 3. Parser and Specification Design Takeaways

- **Grammar Composability**: Defining generic tagged-parameter and modifier productions once prevents O(N^2) grammar conflicts across independent protocol extensions.
- **Tolerant vs. Strict Boundaries**: Clients must send extension syntax only after confirming the corresponding capability in the server's `CAPABILITY` list, while servers and parsers should match return item names case-insensitively and reject unrecognized extension parameters cleanly with `BAD` rather than terminating the connection.

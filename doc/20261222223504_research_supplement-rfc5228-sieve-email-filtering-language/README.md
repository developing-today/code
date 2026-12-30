# Research Supplement: RFC 5228 -- Sieve: An Email Filtering Language

- Batch: `21513-b556` (Track C, items `C739-C741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - IETF RFC 5228 (Standards Track, January 2008, P. Guenther & T. Showalter, obsoleting RFC 3028): `https://www.rfc-editor.org/info/rfc5228/`
  - RFC Editor Sieve Subject Index: `https://www.rfc-editor.org/subjects/sieve/`

## 1. Design Philosophy and Safety Model

RFC 5228 specifies the base **Sieve** email filtering language, designed to execute user-authored mail-routing rules safely inside a mail delivery agent (MDA) without granting general-purpose shell execution. To guarantee termination and predictable resource bounds on multi-tenant mail servers, the base language intentionally omits arbitrary loops, user-defined functions, and mutable variables (leaving bounded extensions to opt-in RFCs declared via `require`).

## 2. Lexical Structure, Encoding, and Grammar

- **Character Set**: All syntax tokens outside strings and comments are strictly US-ASCII; strings and comments may contain UTF-8 octets.
- **Whitespace and Comments**: Whitespace consists of spaces, tabs, and CRLF newlines. Both hash (`# ...`) line comments and non-nesting bracketed (`/* ... */`) comments are supported.
- **Literal Data**: Limited to non-negative decimal numbers (with optional `K`/`M`/`G` binary quantifiers), quoted or multi-line `text:` strings, and string lists (`["a", "b"]`). Implementations **SHOULD** support the `encoded-character` extension for embedding arbitrary hex octets or Unicode code points.
- **Commands**: Every command starts with an identifier followed by optional tagged arguments (`:tag`), positional arguments, test commands, or `{ ... }` command blocks.

## 3. String Matching, Comparators, and Header Semantics

RFC 5228 defines three built-in match types for string tests:

1. `:is` -- Exact match (the empty key `""` matches only an empty value under `:is`).
2. `:contains` -- Substring match.
3. `:matches` -- Wildcard match using `*` (zero or more characters) and `?` (single character, where "character" is defined by the active comparator -- single octet for octet comparators vs. full UTF-8 character for Unicode comparators; escaped via `\*` and `\?`).

Comparators govern case folding and collation (defaulting to `i;ascii-casemap`), while address tests default to `:all` when no address-part (`:localpart`, `:domain`, `:all`) is supplied. For `header` tests, trailing colons are excluded from header names (e.g., `"From"`, never `"From:"`), and syntactically invalid header names in tests **MUST NOT** raise a runtime error (they simply fail to match).

## 4. Extensibility via `require` and Implicit Keep

- **Explicit Capability Negotiation**: Any non-base test, action, or comparator (such as `fileinto`, `reject`, `vacation`, `variables`, `body`, `mime`) must be declared upfront via `require [...]`. Scripts referencing unsupported extensions fail at compile/upload time rather than silently misrouting mail.
- **Implicit Keep**: If a script finishes executing without invoking an action that cancels the implicit keep (such as `discard`, `fileinto`, or `redirect`), the message is delivered to the user's default mailbox, preventing accidental mail loss from partial rule matches.

## 5. Engineering Relevance for `developing-today/code`

- **Safe Policy DSL Pattern**: Sieve's combination of total termination (no unbounded loops), explicit capability negotiation (`require`), fail-safe default action (`implicit keep`), and deterministic comparator semantics provides a proven blueprint for user-editable routing, webhook filtering, and notification rules in `developing-today/code`.

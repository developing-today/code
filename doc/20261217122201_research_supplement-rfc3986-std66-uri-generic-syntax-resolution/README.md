# RFC 3986 (STD 66): Uniform Resource Identifier (URI) Generic Syntax and Relative Resolution

- **Track / Cells**: Track C (`C394`-`C396`)
- **Batch / Seat**: `21513-b298` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [RFC 3986: Uniform Resource Identifier (URI): Generic Syntax](https://www.rfc-editor.org/info/rfc3986/)
  - [STD 66 Subseries Record](https://www.rfc-editor.org/info/std66/)

## 1. Scope and Architectural Role

RFC 3986 (Internet Standard STD 66, January 2005; Berners-Lee, Fielding, and Masinter) defines the scheme-independent generic syntax for Uniform Resource Identifiers (URIs). Rather than defining a generative grammar for every scheme, RFC 3986 specifies a superset grammar that allows any generic parser to decompose a URI reference into five canonical components -- `scheme`, `authority`, `path`, `query`, and `fragment` -- before delegating scheme-specific interpretation to the scheme handler.

### Five-Component Decomposition

| Component   | Delimiter Rule                                                   | Genericity & Parsing Notes                                                                                               |
| ----------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `scheme`    | Terminated by `:` (`ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`) | Case-insensitive; canonical form is lowercase. Identifies the naming and resolution specification.                       |
| `authority` | Preceded by `//`, terminated by `/`, `?`, `#`, or end of URI     | Optional `[ userinfo "@" ] host [ ":" port ]`. Supports IPv4, bracketed IPv6 (`[2001:db8::7]`), IPvFuture, and reg-name. |
| `path`      | Required syntactically (may be empty)                            | Hierarchical segments separated by `/` or opaque to generic resolution depending on scheme.                              |
| `query`     | Preceded by `?`, terminated by `#` or end of URI                 | Carries non-hierarchical data; key-value `a=b&c=d` conventions are application-defined, not mandated by RFC 3986.        |
| `fragment`  | Preceded by `#`, runs to end of URI                              | Identifies a secondary resource evaluated client-side against the retrieved representation media type.                   |

## 2. Character Classes and Percent-Encoding Invariants

RFC 3986 strictly separates **unreserved** characters from **reserved** delimiters (`gen-delims` and `sub-delims`):

- **Unreserved**: `ALPHA / DIGIT / "-" / "." / "_" / "~"`. Percent-encoding an unreserved character produces an equivalent URI, and syntax-based normalization decodes percent-encoded unreserved octets back to their literal ASCII characters.
- **Reserved**: `gen-delims` (`:`, `/`, `?`, `#`, `[`, `]`, `@`) and `sub-delims` (`!`, `$`, `&`, `'`, `(`, `)`, `*`, `+`, `,`, `;`, `=`). Reserved characters act as structural delimiters; percent-encoding a reserved character changes its role from delimiter to literal data, so parsers MUST NOT blindly decode reserved characters before component splitting.
- **Percent-encoding (`%HEXDIG HEXDIG`)**: Canonical uppercase hexadecimal digits (`%2F`, not `%2f`) are required for syntax-based normalization. Non-ASCII data must be UTF-8 encoded prior to percent-encoding in modern schemes.

## 3. Relative Reference Resolution and Dot-Segment Removal

Section 5 defines the deterministic algorithm for transforming a relative URI reference `R` against a parsed base URI `Base` into a target URI `T`:

1. **Base URI Establishment**: Precedence order is (a) base URI embedded in content, (b) base URI of the encapsulating entity, (c) URI used to retrieve the entity, and (d) application-defined default base URI.
2. **Component Inheritance**: If `R.scheme` is defined, all components come from `R` (with dot segments removed from `R.path`). Otherwise, `T.scheme = Base.scheme`, and inheritance cascades down through `authority`, `path`, and `query` (while `T.fragment = R.fragment` always).
3. **`remove_dot_segments` Algorithm**: Processes `.` and `..` path segments left-to-right via an input buffer and output stack without requiring filesystem access, ensuring `..` cannot traverse above the root `/` in generic URI resolution.

## 4. Normalization Ladder and Security Considerations

Section 6 organizes URI comparison along a cost-versus-precision ladder:

1. **Simple String Comparison**: Byte-for-byte equality; zero false positives, highest false negatives.
2. **Syntax-Based Normalization**: Lowercase `scheme` and `host`, uppercase percent-encoding hex digits, decode percent-encoded unreserved characters, and apply `remove_dot_segments`.
3. **Scheme-Based Normalization**: Elide default ports (`:80` for `http`, `:443` for `https`), normalize empty paths to `/` where scheme rules permit.
4. **Protocol-Based Normalization**: Observe redirects or server-side canonicalization (highest cost, network-dependent).

### Implementation Pitfalls for Systems & Parsers

- **Split-Before-Decode**: Always parse component boundaries (`scheme`, `authority`, `path`, `query`, `fragment`) BEFORE percent-decoding; decoding `%2F` or `%40` early enables path traversal and authority-confusion vulnerabilities.
- **IPv6 Literal Validation**: Bracketed IPv6 literals allow at most one `::` zero-elision sequence and optional embedded dotted-quad IPv4 in the least-significant 32 bits; reject zone IDs or unbracketed colons in host positions unless explicitly scoped by RFC 6874.
- **Empty Authority vs. Absent Authority**: `file:///etc/hosts` has an empty authority (`""`) and path `/etc/hosts`, whereas `file:/etc/hosts` has an undefined authority; serializers must preserve the `//` distinction.
  | Component | Delimiter Rule | Genericity & Parsing Notes |
  | --- | --- | --- |
  | `scheme` | Terminated by `:` (`ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`) | Case-insensitive; canonical form is lowercase. Identifies the naming and resolution specification. |
  | `authority` | Preceded by `//`, terminated by `/`, `?`, `#`, or end of URI | Optional `[ userinfo "@" ] host [ ":" port ]`. Supports IPv4, bracketed IPv6 (`[2001:db8::7]`), IPvFuture, and reg-name. |
  | `path` | Required syntactically (may be empty) | Hierarchical segments separated by `/` or opaque to generic resolution depending on scheme. |
  | `query` | Preceded by `?`, terminated by `#` or end of URI | Carries non-hierarchical data; key-value `a=b&c=d` conventions are application-defined, not mandated by RFC 3986. |
  | `fragment` | Preceded by `#`, runs to end of URI | Identifies a secondary resource evaluated client-side against the retrieved representation media type. |

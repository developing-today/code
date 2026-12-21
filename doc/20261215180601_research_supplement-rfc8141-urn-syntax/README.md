# Research Supplement: RFC 8141 Uniform Resource Names (URNs)

- **Batch**: `21513-b217` (`code-producer-seat`)
- **Track / Tasks**: Track C (`C286`, `C287`, `C288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8141, _Uniform Resource Names (URNs)_, P. Saint-Andre and J. Klensin, Standards Track, April 2017 (obsoletes RFC 2141): https://www.rfc-editor.org/info/rfc8141/
  - URN Syntax and Component Reference: https://http.dev/urn

## 1. Core Architectural Model (C286)

RFC 8141 defines Uniform Resource Names (URNs) as persistent, location-independent resource identifiers within the URI framework. Unlike arbitrary URLs, URNs rest on two foundational assumptions:

1. **Managed assignment**: The process of assigning a URN within a namespace is managed rather than ad-hoc, supporting long-term persistence independent of network location or transport protocol.
2. **Managed namespace space**: The space of URN Namespace Identifiers (NIDs) is centrally managed through the IANA URN Namespaces registry.

The core assigned-name form is:

```text
urn:<NID>:<NSS>
```

where `<NID>` is the Namespace Identifier and `<NSS>` is the Namespace-Specific String whose internal structure and assignment rules are governed by the namespace registration.

## 2. Syntax and Optional Components (C287)

RFC 8141 extends the assigned-name core (`urn:<NID>:<NSS>`) with three optional components that carry resolution hints, resource queries, or fragment references without altering the underlying assigned name:

| Component     | Delimiter Prefix | Termination Boundary | Role                                                         |
| :------------ | :--------------- | :------------------- | :----------------------------------------------------------- |
| `r-component` | `?+`             | Ends at `?=` or `#`  | Parameters passed to a URN resolution service                |
| `q-component` | `?=`             | Ends at `#`          | Query parameters forwarded to the resolved resource          |
| `f-component` | `#`              | End of URN           | Client-side fragment identifier within the resolved resource |

### Delimiter Strictness

- A bare `?` character appearing outside an `r-component`, `q-component`, or `f-component` that is not immediately followed by `+` or `=` is undefined in RFC 8141 and SHOULD be treated as a syntax error by parsers.
- Because `r-component` and `q-component` are distinct from the assigned name (`urn:<NID>:<NSS>`), resolution services and clients can pass operational parameters without mutating the persistent identifier.

## 3. Namespace Registration and Lexical Equivalence (C288)

### Formal vs. Informal Namespaces

- **Formal namespaces**: Registered through a structured review process in which the registrant selects a meaningful NID (for example, `ietf`, `isbn`, or `uuid`) and publishes a namespace specification defining `<NSS>` syntax and persistence rules.
- **Informal namespaces**: Assigned a sequential numeric NID by IANA in the form `urn-<number>`, intended for lower-ceremony or experimental identifier spaces that still require global uniqueness.

### Lexical Equivalence Rules

URN lexical equivalence compares two URNs strictly on their assigned-name portion (`urn:<NID>:<NSS>`), ignoring optional `r-`, `q-`, and `f-components` for identity matching:

1. **Scheme and NID case-insensitivity**: Normalize `urn:` and `<NID>` to lowercase ASCII.
2. **Percent-encoding hex normalization**: Normalize hexadecimal digits inside percent-encoded octets (for example, `%2f` vs `%2F`) to a consistent case without decoding or removing the percent-encoding.
3. **Octet-by-octet comparison**: Compare the normalized `<NSS>` octets directly unless a namespace-specific equivalence rule is explicitly defined and invoked.

## 4. Implementation Checklist for Spec-Gen Tooling

- Parse `urn:<NID>:<NSS>` case-insensitively for the `urn` scheme and `<NID>`, while preserving `<NSS>` case.
- Reject unescaped `?` outside `r-`/`q-`/`f-` components when not immediately followed by `+` or `=`.
- Strip `r-component` (`?+...`), `q-component` (`?=...`), and `f-component` (`#...`) before computing canonical URN identity keys.
- Preserve percent-encoded sequences verbatim during lexical equivalence normalization, normalizing only hex digit casing.

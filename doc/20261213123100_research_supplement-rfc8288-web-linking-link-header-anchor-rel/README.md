# Research Supplement: `RFC 8288` -- Web Linking & HTTP `Link` Header Field

- **Batch**: `21513-b109` (`code-producer-seat`)
- **Track / Cells**: Track C (`C142`-`C144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the data model and HTTP header serialization rules for typed Web links from [RFC 8288: Web Linking](https://www.rfc-editor.org/rfc/rfc8288.html) (October 2017, M. Nottingham) and the [HTTP `Link` Header Reference](https://http.dev/link).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Link Header Syntax & Multi-Link Equivalence

A `Link` HTTP header field conveys one or more typed relationships between a **link context** (by default the requested resource) and a **link target** URI enclosed in angle brackets (`<URI>`), followed by semicolon-delimited parameters:

- **Required `rel` Parameter**: Every link must specify a `rel` relation type. A single `rel` attribute value can carry multiple space-separated relation types between the same context and target (e.g., `rel="start http://example.net/relation/other"`).
- **Registered vs Extension Relation Types**: Short tokens such as `previous`, `next`, `start`, `copyright`, `canonical`, `alternate`, or `preload` are registered relation types; full URIs (e.g., `http://example.net/foo`) serve as collision-free extension relation types without requiring IANA registration.
- **Header Combining**: Multiple links may be serialized either as comma-separated entries in a single `Link` header or across multiple `Link` header lines; both forms are semantically equivalent.

### 2.2 Context Override (`anchor`) & Target Attributes

- **`anchor` Parameter**: Overrides the default link context (the current resource) with an explicit URI or fragment (e.g., `Link: </terms>; rel="copyright"; anchor="#foo"` binds copyright terms only to fragment `#foo`).
- **Internationalized Titles (`title*`)**: Non-ASCII titles and language tags use RFC 8187 encoding via `title*` (e.g., `title*=UTF-8'de'n%c3%a4chstes%20Kapitel`).
- **Additional Target Attributes**: `hreflang` (language/region variants), `media`, `type` (target MIME type hint), and fetch-related directives such as `as` and `crossorigin` for resource hints.

## 3. Architecture & Operational Guardrails

| Hazard                                               | Root Cause                                                                         | Guardrail                                                                                                         |
| ---------------------------------------------------- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Naive comma-splitting breaks `Link` parsing          | Target URIs or quoted parameter values (`title="..."`) can legally contain commas  | Parse `Link` headers with an RFC 8288-compliant parser that respects `<...>` angle brackets and quoted strings    |
| Dropping `anchor` misattributes link scope           | Consumers assume every `Link` header applies to the entire response representation | Inspect the `anchor` parameter and resolve it relative to the response context before indexing or applying a link |
| Unregistered custom `rel` tokens collide across APIs | Inventing bare tokens like `rel="cursor"` instead of URI-based extension relations | Use registered IANA relation types where applicable, or full extension URIs for domain-specific links             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8288: Web Linking -- RFC Editor](https://www.rfc-editor.org/rfc/rfc8288.html)
- [Link -- Expert Guide to HTTP Headers (http.dev)](https://http.dev/link)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Naive comma-splitting breaks `Link` parsing | Target URIs or quoted parameter values (`title="..."`) can legally contain commas | Parse `Link` headers with an RFC 8288-compliant parser that respects `<...>` angle brackets and quoted strings |
  | Dropping `anchor` misattributes link scope | Consumers assume every `Link` header applies to the entire response representation | Inspect the `anchor` parameter and resolve it relative to the response context before indexing or applying a link |
  | Unregistered custom `rel` tokens collide across APIs | Inventing bare tokens like `rel="cursor"` instead of URI-based extension relations | Use registered IANA relation types where applicable, or full extension URIs for domain-specific links |

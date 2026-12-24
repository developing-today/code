# Research Supplement: RFC 9110 -- `Accept-Language` & `Content-Language` Semantics

- **Batch**: `21513-b165` (`code-producer-seat`)
- **Track / Cells**: Track E (`E217`-`E219`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (June 2022), specifically Section 8.5 (`Content-Language`) and Section 12.5.4 (`Accept-Language`), clarifying the grammatical distinction between BCP 47 language tags and language ranges, intended-audience metadata semantics, and cache/negotiation implications.

## 2. `Content-Language`: Intended Audience Metadata (`E217`)

- **Audience, not exhaustive content inventory (Section 8.5)**: RFC 9110 defines `Content-Language` as describing the natural language(s) of the _intended audience_ for the representation. A technical document intended for English-speaking readers that quotes French phrases still targets an English audience (`Content-Language: en`), whereas a bilingual manual intended for both English and French readers can list multiple BCP 47 language tags.
- **Strict tag syntax**: Unlike `Accept-Language`, `Content-Language` carries concrete BCP 47 language tags (per RFC 5646) rather than wildcard language ranges.

## 3. `Accept-Language`: Language Ranges & Quality Weights (`E218`)

- **ABNF grammar (Section 12.5.4)**:
  ```abnf
  Accept-Language = #( language-range [ weight ] )
  ```
- **Broader matching production**: `Accept-Language` uses the broader `language-range` production (including wildcard `*` and prefix ranges such as `en` matching `en-US` or `en-GB`) paired with optional quality `weight` parameters (`;q=...`) so user agents can express ordered natural-language preferences during proactive content negotiation.

## 4. Negotiation & Caching Hygiene (`E219`)

- **Pair negotiation with `Vary: Accept-Language` (Section 12.5.5)**: Whenever an origin server selects different representations based on `Accept-Language`, it must declare `Vary: Accept-Language` so shared caches do not serve a localized response to a client requesting a different language.
- **Graceful fallback & explicit language selection**: Because `Accept-Language` reflects browser defaults that may not match a user's preference for a specific site, servers should fall back cleanly when no requested language range matches and provide explicit locale-specific URIs when deterministic sharing and cacheability matter.

## 5. Actionable Engineering Takeaways

1. **Validate `Content-Language` with BCP 47 tags, not wildcards**: Reject `*` in outgoing `Content-Language` headers; reserve `language-range` parsing for incoming `Accept-Language` headers.
2. **Normalize `Accept-Language` before cache keying**: Full raw `Accept-Language` strings have high cardinality; map incoming preferences to the server's supported locale set at the edge or route to locale-prefixed URLs.
3. **Never infer content language solely from IP geolocation**: Honor `Accept-Language` and explicit user preferences first, emitting accurate `Content-Language` and `Vary` headers on negotiated responses.

## 6. References

- [RFC 9110: HTTP Semantics (IETF Datatracker HTML)](https://datatracker.ietf.org/doc/html/rfc9110)
- [RFC 9110 Document Overview (IETF Datatracker)](https://datatracker.ietf.org/doc/rfc9110/)

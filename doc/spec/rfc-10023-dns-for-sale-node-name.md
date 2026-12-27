# RFC 10023: The "_for-sale" Underscored and Globally Scoped DNS Node Name

- **Source:** [RFC 10023](https://www.rfc-editor.org/info/rfc10023/)
- **DOI:** `10.17487/RFC10023`
- **Status:** Informational (IETF Stream, Individual Submission / General Area)
- **Published:** July 2026
- **Author:** M. Davids (SIDN Labs)
- **Registry Basis:** RFC 8552 (Scoped Interpretation of DNS Resource Records through "Underscored" Naming of Attribute Leaves)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose

RFC 10023 defines the `_for-sale` underscored DNS attribute leaf node (`_for-sale.<domain>`) to publish a machine-readable, standardized DNS `TXT` indication that a domain name is available for sale, along with optional contact, URI, opaque marketplace code, or indicative asking-price metadata.

## 2. TXT Record Format and Tag Grammar (Sections 2.1-2.4)

### 2.1 Single Character-String Requirement

- Each `_for-sale` `TXT` record **MUST** consist of a **single DNS character-string** (maximum 255 octets). Multi-string `TXT` concatenation is not used for `_for-sale` records.
- The string **MUST** begin with the exact case-sensitive version prefix `v=FORSALE1;`, optionally followed by **at most one** `tag=value` pair.
- All tag names are case-sensitive, 4-character lowercase ASCII tokens:

| Tag     | Syntax / Bounds                                     | Semantics                                                                                                                                                                                            |
| ------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fcod=` | `1*239OCTET`                                        | Opaque party-specific code (for example, `EXCO-...` used by registries or registrars for redirect mapping).                                                                                          |
| `ftxt=` | `1*239OCTET`                                        | Concise human-readable UTF-8 text (RFC 5198 / RFC 9839 Section 4.3). Avoid control characters `%x09`, `%x0A`, `%x0D`; consumers sanitize disallowed sequences with space or `U+FFFD`.                |
| `furi=` | Single RFC 3986 URI or RFC 3987 IRI                 | Contact or listing reference. Recommended schemes: `http`, `https`, `mailto`, `tel` (`https` preferred).                                                                                             |
| `fval=` | `fval-currency` + `fval-amount` (2-239 chars total) | Indicative, non-binding asking price. `fval-currency` is `1*%x41-5A` (ISO 4217 3-letter fiat code recommended, or cryptocurrency ticker such as `BTC`); `fval-amount` is `int-part ["." frac-part]`. |

### 2.2 RRset Handling

- Multiple `TXT` records **MAY** appear in the `_for-sale.<domain>` RRset, with each `tag=value` pair unique across the set.
- `TXT` records in the RRset that do not begin with the valid `v=FORSALE1;` version tag are ignored as `_for-sale` indicators.
- Presence of a valid `v=FORSALE1;` prefix with absent or malformed content **SHOULD** still be treated as signaling that the domain is for sale.

## 3. Placement, Scope, and Operational Rules (Sections 2.5-5)

- **Leaf-Only Placement:** `_for-sale` **MUST** be a leaf node. Sub-labels beneath `_for-sale` (e.g., `xyz._for-sale.example.`) are non-conformant, and wildcard placements such as `_for-sale.*.example.` are invalid.
- **Out-of-Scope Trees:** Processors **MUST** ignore `_for-sale` records under `.arpa` (and RFC 6761 special-use domains are out of scope).
- **Recommended TTL:** Zone operators SHOULD publish `_for-sale` records with a TTL of `<= 3600` seconds so availability changes propagate promptly.
- **Raw RDATA Parsing:** Parsers **MUST** operate on raw DNS wire RDATA rather than escaped zone-file presentation format.

## 4. Security and Presentation Considerations (Section 5)

- **No Automatic Redirects:** User agents and processors **MUST NOT** automatically redirect users to an `furi=` target without explicit user confirmation.
- **Input Sanitization:** Because DNS `TXT` payloads are attacker-controlled external strings, consumers **MUST** sanitize `ftxt=`, `furi=`, `fcod=`, and `fval=` outputs to defend against XSS, SQL injection, Unicode bidirectional overrides, and homograph spoofing.
- **Price Disclaimers:** Applications displaying `fval=` **SHOULD** present a clear disclaimer that the figure is indicative only and not a legally binding offer.

## 5. IANA Registration (Section 6)

- Registered `TXT` for `_for-sale` in the IANA `"Underscored and Globally Scoped DNS Node Names"` registry (established by RFC 8552).

## 6. Implementation Checklist

1. Query `TXT` at `_for-sale.<domain>`, ignoring queries under `.arpa` and RFC 6761 special-use namespaces.
2. Parse raw RDATA and enforce single character-string (`<= 255` octets) records starting with exact `v=FORSALE1;`.
3. Allow at most one recognized tag (`fcod=`, `ftxt=`, `furi=`, `fval=`) per record; still flag the domain as for sale if `v=FORSALE1;` is valid even when optional content is empty or malformed.
4. Sanitize all displayed fields, restrict `furi=` schemes (`https` preferred), never auto-redirect, and label `fval=` amounts as non-binding.

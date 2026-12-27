# Research Supplement: RFC 9676 - LEX URN Namespace for Sources of Law

- **Batch / Track**: 21513-b670 / Track E (E886-E888)
- **Primary Source**: IETF RFC 9676, *LEX: A Uniform Resource Name (URN) Namespace for Sources of Law*, Informational (Independent Submission), May 2025
- **Authors**: P. Spinosa, E. Francesconi, C. Lupo
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9676/ (DOI: 10.17487/RFC9676)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9676 registers the `urn:lex` Formal URN Namespace (RFC 8141) to assign persistent, location-independent, language-neutral, transparent, and reversible identifiers to sources of law (legislation, case law, regulations, administrative acts, and bills). Grounded in the FRBR bibliographic model (work, expression, manifestation, item), LEX separates jurisdictional governance from local document naming and specifies a DNS NAPTR-based distributed resolution architecture (`lex.urn.arpa`) with server-transmitted partition references (`~`).

## 2. Identifier Grammar, FRBR Layering & Resolution

### 2.1 Hierarchical URN Structure

- **Top-Level Form**: `urn:lex:<jurisdiction>:<local-name>`, where `jurisdiction` pairs an ISO 3166-1 / ccTLD or organization domain `jurisdiction-code` with optional `;`-delimited `jurisdiction-unit` sub-levels (e.g., `br;sao.paulo;campinas`).
- **FRBR Local-Name Layers**: `local-name = work ["@" expression] ["$" manifestation]`:
  - `work`: `authority ":" measure ":" details *(":" annex)` (dates in ISO 8601 `YYYY-MM-DD`, optional `|` local calendar date, and `lex-<N>` discriminator for unnumbered acts).
  - `expression`: `version [":" language]` (tracks amendments, errata, effective dates, and RFC 5646 language tags; supports multilingual and multi-signatory aliases).
  - `manifestation`: `editor ":" format [":" component [":" feature]]` (publisher domain, MIME type with `/` replaced by `-`, and attributes such as anonymized text).
- **Server-Transmitted Partition References**: Uses `~` (`URN-document "~" partition-id`) instead of `#` so browsers and clients transmit sub-document partition IDs (e.g., `~art15;par3`) to resolvers, which may extract only the requested block or rewrite to an HTTP `#` fragment.

### 2.2 Normalization, Persistence & Distributed Resolution

- **Canonicalization**: Case-insensitive; recommends basic ASCII transliteration (fallback: UTF-8 percent-encoding plus Punycode for DNS queries), dot-separated words with connectives removed, expanded acronyms, and Western Arabic ordinals.
- **Immutability Governance**: Jurisdiction codes registered via Expert Review (CNR-maintained registry) MUST NOT be renamed or deleted -- only marked `obsolete` to preserve URN persistence.
- **DDDS / NAPTR Resolution**: Clients initiate DNS NAPTR queries under `lex.urn.arpa` (`lex-nameserver.nic.it`), delegating per-jurisdiction sub-zones to relational catalogues that handle aliases, partial/heuristic citation matching, and RFC 8288 version links (`current`, `self`, `next`, `previous`, `first`).

## 3. Architectural Applicability to developing-today/code

- **Layered Identity & Content Addressing (`id`, `atlas`)**: Separating logical work identity (`work`), temporal/language revisions (`@expression`), and concrete encodings (`$manifestation`) is a rigorous pattern for versioned documents and multi-format artifacts.
- **Server-Visible Sub-Resource Addressing (`~`)**: Using a non-fragment delimiter when clients need server-side slice extraction -- then mapping to `#` only at HTTP presentation time -- avoids transferring whole documents when citing a single block.
- **Never-Delete Namespace Governance**: Marking retired namespace prefixes `obsolete` instead of deleting or renaming them preserves long-term link integrity across federated catalogues.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.

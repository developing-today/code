# Research Supplement: RFC 5892 -- Unicode Code Points and IDNA (IDNA2008)

- Batch: `21513-b555` (Track E, items `E736-E738`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - IETF RFC 5892 (Standards Track, August 2010, P. Faltstrom): `https://www.rfc-editor.org/info/rfc5892/`
  - RFC Editor Unicode Subject Index: `https://www.rfc-editor.org/subjects/unicode/`
  - RFC Editor IDN Subject Index: `https://www.rfc-editor.org/subjects/idn/`

## 1. Scope and Role in IDNA2008

RFC 5892 defines the algorithm that derives IDNA2008 validity properties for every Unicode code point from Unicode character database properties rather than relying on a fixed static version-locked character table (as IDNA2003 Stringprep/Nameprep did). By expressing inclusion and exclusion through property-based categories, RFC 5892 decouples IDNA label validation from a single Unicode release while preserving backward compatibility across Unicode upgrades.

## 2. Derived Property Values

RFC 5892 partitions the Unicode code space into five mutually exclusive derived property values:

1. `PVALID` -- Code points unconditionally allowed in U-labels (subject to label-level rules in RFC 5891 and bidirectional rules in RFC 5893).
2. `CONTEXTJ` -- Join control characters (e.g., ZERO WIDTH NON-JOINER `U+200C` and ZERO WIDTH JOINER `U+200D`) allowed only when an associated contextual rule in Appendix A evaluates to true.
3. `CONTEXTO` -- Other characters requiring a contextual rule for registration, and optionally checked at lookup depending on the rule's `Lookup` flag (e.g., Greek Keraia `U+0375`, Hebrew Gershayim `U+05F4`, Middle Dot `U+00B7`, Katakana Middle Dot `U+30FB`, Arabic-Indic digits).
4. `DISALLOWED` -- Code points prohibited in IDNA2008 U-labels (including uppercase/compatibility-mapped characters, symbols, punctuation, and control characters).
5. `UNASSIGNED` -- Code points whose Unicode General Category is `Cn` (unassigned) and which are not noncharacters.

## 3. Normative Classification Categories and Calculation Order

Sections 2 and 3 of RFC 5892 evaluate candidate code points against ordered category predicates (`A` through `J`):

- **Exceptions (`F`) and BackwardCompatible (`G`)**: Evaluated before general derivation rules so explicit protocol overrides and cross-version stability guarantees take precedence over general Unicode property shifts.
- **Unassigned (`J`)**: Maps unassigned code points directly to `UNASSIGNED`.
- **LDH (`A`, `0-9`, `a-z`, `-`) and LetterDigits (`A`)**: Captures ASCII LDH and Unicode letters, combining marks, and decimal numbers (`Ll`, `Lu`, `Lo`, `Nd`, `Lm`, `Mn`, `Mc`).
- **Unstable (`B`)**: Excludes any code point `cp` where `toNFKC(toCaseFold(toNFKC(cp))) != cp`, ensuring U-labels are already case-folded and NFKC-normalized without implicit protocol mapping.
- **IgnorableProperties (`C`), IgnorableBlocks (`D`), and OldHangulJamo (`I`)**: Filters out default-ignorable code points, noncharacters, variation selectors, combining diacritical marks for symbols, and conjoining Hangul Jamo.
- **JoinControl (`H`)**: Classifies join controls as `CONTEXTJ`.

## 4. Contextual Rule Framework (Appendix A) and IANA Registry

Appendix A specifies contextual rules using deterministic pseudo-code primitives: `FirstChar`, `LastChar`, `Before(cp)`, `After(cp)`, `Script(cp)`, and `Canonical_Combining_Class(cp)`, paired with a `Lookup: True` or `Lookup: False` flag indicating whether DNS lookup implementations must enforce the rule or whether it applies strictly at registration time.

IANA maintains the **IDNA-Derived Property Value Registry** starting from Unicode 5.2, updated under the IETF Review policy (RFC 5226) whenever new Unicode versions are published, ensuring registries and client resolvers converge on identical `PVALID`/`CONTEXT*`/`DISALLOWED` tables.

## 5. Engineering Relevance for `developing-today/code`

- **Deterministic Identifier Validation**: Any domain, handle, or federation identifier validator in `id` or edge ingress layers should separate normalization/mapping (outside RFC 5892) from strict `PVALID`/`CONTEXTJ`/`CONTEXTO` enforcement.
- **Version-Pinned Tables**: Pinning the Unicode version and generated RFC 5892 derived table in build artifacts prevents silent validation drift between client and server validators across runtime upgrades.
- **Contextual Rule Testing**: Unit test suites should explicitly cover `CONTEXTJ` (`U+200C`, `U+200D`) and `CONTEXTO` (`U+0375`, `U+05F4`) boundary positions (`FirstChar`, `LastChar`, script mismatches) so lookup-time and registration-time checks never conflate `Lookup: True` and `Lookup: False` rules.

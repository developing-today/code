# Research Supplement: RFC 5895 -- IDNA2008 Character Mapping

- **Batch**: `21513-b559` (Track E, items `E742-E744`)
- **Primary References**:
  - [RFC 5895 Info Page](https://www.rfc-editor.org/info/rfc5895/)
  - [IETF Datatracker History for RFC 5895](https://datatracker.ietf.org/doc/rfc5895/history/)
  - [RFC Editor Unicode Subject Index](https://www.rfc-editor.org/subjects/unicode/)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architectural Boundary Between UI Mapping and Normative Protocol

RFC 5895 (Informational, Independent Submission Stream, September 2010, authored by P. Resnick and P. Hoffman) defines the boundary between user-interface character mapping and the normative IDNA2008 protocol suite (RFC 5890--5893). Unlike IDNA2003, which baked case folding and compatibility normalization into the wire-level Stringprep/Nameprep pipeline, IDNA2008 intentionally excludes character mapping from the core protocol so that U-labels remain strictly validated and reversible. RFC 5895 addresses how applications can still handle user-entered input (such as uppercase letters or width variants) before handing labels to IDNA2008 protocol validation.

## 2. The Minimal Four-Step General Mapping Procedure

RFC 5895 describes a minimal, general-purpose four-step mapping procedure intended to bridge common user input expectations and IDNA2008 validity (authored against Unicode 5.2 and advising implementers to consult newer Unicode versions as they are published):

1. Map uppercase characters to their lowercase equivalents (typically via Unicode case folding or locale-aware lowercasing where appropriate).
2. Map fullwidth and halfwidth characters to their decomposition equivalents.
3. Apply Unicode Normalization Form C (NFC) so combining sequences are canonically composed.
4. Map alternative label separators (such as ideographic full stop) to ASCII `.` (`U+002E`) before splitting domain labels.

## 3. Section 3 Caution Against Blind Implementation

A central contribution of RFC 5895 is its explicit warning in Section 3 against blindly implementing the four-step procedure verbatim without analyzing locale and application UI context. Character mappings that feel natural in one locale or input method can distort user intent or create visual confusables in another. Applications must therefore treat mapping as a UI-layer ergonomics policy rather than an invisible, universal wire transformation, and must preserve strict IDNA2008 validation after any UI mapping step.

## 4. Relevance to developing-today/code

For identifier normalization, domain handling, and user-facing input sanitizers in `developing-today/code`:

1. Keep UI input normalization cleanly decoupled from canonical protocol validation and storage keys.
2. Document exact Unicode version and normalization form (NFC) assumptions wherever user-entered identifiers are canonicalized.
3. Avoid silent, locale-blind character folding inside core transport or security-sensitive comparison layers.

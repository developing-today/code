# RFC 3987: Internationalized Resource Identifiers (IRIs), UTF-8 Mapping, and Bidi Constraints

- **Track / Cells**: Track C (`C397`-`C399`)
- **Batch / Seat**: `21513-b300` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [RFC 3987: Internationalized Resource Identifiers (IRIs)](https://www.rfc-editor.org/info/rfc3987/)
  - [RFC 3986: Uniform Resource Identifier (URI): Generic Syntax](https://www.rfc-editor.org/info/rfc3986/)

## 1. Relationship Between IRIs and RFC 3986 URIs

RFC 3987 (January 2005; Duerst and Suignard) defines the **Internationalized Resource Identifier (IRI)** as a distinct protocol element extending RFC 3986 URIs from US-ASCII to sequences of characters from the Universal Character Set (Unicode / ISO 10646). Every valid URI is already a valid IRI, while protocols and file formats that historically accept only URIs must explicitly opt into accepting IRIs or map IRIs to URIs at protocol boundaries.

- **Grammar Prefixing**: Non-terminals that differ from RFC 3986 rename `URI` to `IRI` or prefix `i` (for example, `ihier-part`, `ipath`, `iquery`, `ifragment`, `ucschar`, `iprivate`).
- **Scope**: IRI support may be adopted for an entire scheme, for specific components (such as fragments), or selectively during protocol revisions.

## 2. Deterministic IRI-to-URI and URI-to-IRI Mapping

| Direction      | Core Algorithm (RFC 3987 Section 3)                                                                                                                                                                                                                                                                                 | Critical Edge Cases                                                                                                                                                                                               |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **IRI -> URI** | 1. Encode each non-ASCII character (and disallowed ASCII) into UTF-8 octets (RFC 3629). 2. Convert each octet to `%HH` using uppercase hex digits. 3. Replace the original character with the `%HH` sequence.                                                                                                       | Existing `%HH` triplets and reserved URI delimiters are preserved without double-encoding; internationalized domain names (`ireg-name`) may additionally undergo IDNA/Punycode conversion when resolved over DNS. |
| **URI -> IRI** | 1. Convert percent-encodings to octets EXCEPT `%`, RFC 3986 `reserved` characters, and US-ASCII characters disallowed in URIs. 2. Re-percent-encode any octet not belonging to a strictly valid UTF-8 sequence. 3. Decode valid UTF-8 sequences into Unicode characters (excluding disallowed IRI/bidi characters). | Never blindly decode percent-encoded reserved delimiters (`%2F`, `%3F`, `%23`), and reject overlong or invalid UTF-8 sequences by re-percent-encoding them.                                                       |

## 3. Bidirectional (Bidi) Character Constraints

Section 4 of RFC 3987 defines strict rules to keep logical and visual representations predictable when IRIs contain right-to-left scripts (Arabic, Hebrew):

- **Forbidden Formatting Controls**: IRIs MUST NOT contain invisible bidirectional formatting characters (`LRM`, `RLM`, `LRE`, `RLE`, `LRO`, `RLO`, `PDF`), because they alter visual order without being reliably transcribable by users.
- **Component-Level Script Coherence**: A component SHOULD NOT mix right-to-left and left-to-right characters, and a component containing right-to-left characters SHOULD both start and end with right-to-left characters.

## 4. Security and Equivalence Implications

- **Homograph & Normalization Risks**: Visually identical Unicode sequences (composed NFC vs. decomposed NFD, or cross-script confusables) produce different UTF-8 byte sequences and therefore different percent-encoded URIs unless normalized carefully before comparison.
- **Boundary Conversion Discipline**: Keep IRIs in Unicode form for presentation/authoring and convert to RFC 3986 URIs strictly at wire-protocol boundaries that require ASCII.
  | Direction | Core Algorithm (RFC 3987 Section 3) | Critical Edge Cases |
  | --- | --- | --- |
  | **IRI -> URI** | 1. Encode each non-ASCII character (and disallowed ASCII) into UTF-8 octets (RFC 3629). 2. Convert each octet to `%HH` using uppercase hex digits. 3. Replace the original character with the `%HH` sequence. | Existing `%HH` triplets and reserved URI delimiters are preserved without double-encoding; internationalized domain names (`ireg-name`) may additionally undergo IDNA/Punycode conversion when resolved over DNS. |
  | **URI -> IRI** | 1. Convert percent-encodings to octets EXCEPT `%`, RFC 3986 `reserved` characters, and US-ASCII characters disallowed in URIs. 2. Re-percent-encode any octet not belonging to a strictly valid UTF-8 sequence. 3. Decode valid UTF-8 sequences into Unicode characters (excluding disallowed IRI/bidi characters). | Never blindly decode percent-encoded reserved delimiters (`%2F`, `%3F`, `%23`), and reject overlong or invalid UTF-8 sequences by re-percent-encoding them. |

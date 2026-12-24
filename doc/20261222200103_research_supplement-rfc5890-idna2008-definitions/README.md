# RFC 5890: IDNA2008 Definitions and Document Framework

- **Batch**: `21513-b550` (`offset-producer-seat`, Track E: `E730-E732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement summarizes the core terminology, label taxonomy, and document structure of IDNA2008 defined in:

- IETF RFC 5890, _Internationalized Domain Names for Applications (IDNA): Definitions and Document Framework_ (August 2010, Standards Track; obsoletes RFC 3490 in conjunction with RFC 5891 and RFC 5893): `https://www.rfc-editor.org/info/rfc5890/`.

## IDNA2008 Document Suite

RFC 5890 defines the shared terminology for the IDNA2008 specification family:

- **Definitions (RFC 5890)**: Terminology, label classes, and security framework (no IANA actions of its own).
- **Protocol (RFC 5891)**: Core registration and lookup protocol operations (replaces RFC 3490 together with Bidi).
- **Tables (RFC 5892)**: Unicode code point validity properties and IANA registry actions.
- **Bidi (RFC 5893)**: Right-to-left script rules for labels.
- **Rationale (RFC 5894)**: Informative registry and operational guidance (non-normative).

## Core Label Taxonomy (Section 2.3)

- **LDH Label (Section 2.3.1)**: Classical ASCII hostname label restricted to letters, digits, and hyphens ([RFC 0952]).
- **NR-LDH Label (Section 2.3.2.2)**: Non-Reserved LDH label (a valid LDH label that does not carry `--` in the 3rd and 4th positions).
- **ACE Prefix (Section 2.3.2.5)**: The exact ASCII prefix `xn--` ("ASCII-Compatible Encoding") appearing at the start of every A-label.
- **A-label and U-label (Section 2.3.2.1)**:
  - A **U-label** is the Unicode presentation form of an internationalized domain label.
  - An **A-label** is the ASCII-compatible wire form produced by encoding a valid U-label with the Punycode algorithm ([RFC 3492]) and prepending `xn--`.
  - Conversion between valid A-labels and U-labels is symmetric and lossless; RFC 5890 Section 2.3.4 emphasizes that **Punycode** is the encoding algorithm, not a label type name.

## Security Considerations (Section 4)

- Because DNS underpins Internet host and service identity, changes to label validity directly affect spoofing, query trapping, and diversion risks.
- Compared with IDNA2003 (RFC 3490), IDNA2008 separates registration and lookup validation models and tightens label validity checks that applications can enforce before issuing DNS queries.

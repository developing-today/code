# RFC 5891: Internationalized Domain Names in Applications (IDNA2008) -- Protocol

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b552` / Track E (`E733-E735`)
- **Primary Sources**:
  - [RFC 5891 -- Internationalized Domain Names in Applications (IDNA): Protocol](https://www.rfc-editor.org/info/rfc5891/)
  - [IETF Datatracker History for RFC 5891](https://datatracker.ietf.org/doc/rfc5891/history/)
  - [RFC 5890 -- Internationalized Domain Names for Applications (IDNA): Definitions and Document Framework](https://www.rfc-editor.org/info/rfc5890/)

## 1. Role in the IDNA2008 Specification Set

RFC 5891 (Standards Track, August 2010, J. Klensin) defines the core operational protocol of IDNA2008, updating and replacing RFC 3490 (IDNA2003) in combination with the Bidi specification (RFC 5893). Companion documents provide terminology (RFC 5890), Unicode code-point property tables (RFC 5892), and right-to-left script rules (RFC 5893).

IDNA applies to all domain names in protocol domain-name slots unless explicitly excluded:

- Legacy protocols that are not IDN-aware MUST carry IDNs in **A-label** form (ASCII strings prefixed with `xn--`).
- Domain names transmitted in DNS queries and responses MUST be A-labels.
- **U-labels** (Unicode form) MUST be compared as-is without case folding or intermediate mapping; comparison alone does not establish validity.

## 2. Registration Protocol (Section 4)

Registries managing zone files MUST accept only the exact label requested for registration, free of local mappings. Registries MAY accept input as:

1. An `(A-label, U-label)` pair (most preferred, as it enables verification of user intent).
2. An A-label only (recommended over U-label only to avoid ambiguity).
3. A U-label only.

### Validation Rules Before Zone Insertion

Before inserting the resulting A-label into a DNS zone (Section 4.5), candidate labels must pass strict validation (Section 4.2):

- **A-label Integrity**: Strings starting with `xn--` (or supplied in an A-label-reserved context) that are not valid A-labels MUST NOT be placed in IDNA-enabled DNS zones.
- **Unicode Normalization**: U-labels must be in Normalization Form C (NFC); character order is evaluated in on-the-wire order rather than visual display order.
- **Hyphen Restrictions (Section 4.2.3.1)**: A U-label MUST NOT contain `--` in the third and fourth character positions and MUST NOT begin or end with `-`.
- **Contextual Rules**: Every code point classified as `CONTEXTJ` or `CONTEXTO` in RFC 5892 MUST have a non-null contextual rule whose evaluation succeeds; missing, negative, or inconclusive rules invalidate the label.
- **Right-to-Left Scripts (Section 4.2.3.4)**: Any label containing right-to-left characters MUST satisfy the Bidi criteria of RFC 5893.

## 3. Domain Name Lookup Protocol (Section 5)

Client-side lookup intentionally differs from registry registration and follows a defined pipeline:

1. **Label String Input & Conversion to Unicode** (Sections 5.1--5.2).
2. **A-label Input Handling** (Section 5.3): If a label begins with `xn--` (case-insensitively), the lookup client lowercases the A-label and MAY convert it to a U-label for validation.
3. **Validation and Character List Testing** (Section 5.4).
4. **Punycode Conversion** (Section 5.5): Converts validated U-labels to ASCII A-labels via the reversible Punycode algorithm.
5. **DNS Name Resolution** (Section 5.6): Sends the A-label over the DNS wire protocol.

## 4. Operational Implications for Parsers and Validators

- **Separate Registration vs. Lookup Code Paths**: Treating lookup and registration identically either over-rejects valid lookups or permits malformed zone entries.
- **Strict `xn--` Rejection**: Validating hostname syntax per RFC 1123 alone is insufficient when IDNA is active; labels starting with `xn--` must round-trip cleanly through Punycode and satisfy RFC 5891 A-label rules.

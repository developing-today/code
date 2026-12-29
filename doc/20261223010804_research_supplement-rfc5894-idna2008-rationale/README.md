# Research Supplement: RFC 5894 -- IDNA2008 Background, Explanation, and Rationale

- **Batch**: `21513-b561` (Track E, items `E745-E747`)
- **Primary References**:
  - [RFC 5894 Info Page](https://www.rfc-editor.org/info/rfc5894)
  - [Verisign: About IDN Registrations (IDNA2008 Suite Overview)](https://www.verisign.com/resources/internationalized-domain-names/about-idn-registrations/)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Role Within the IDNA2008 Document Suite

RFC 5894 (Informational, August 2010, J. Klensin) supplies the background, architectural explanation, and design rationale for the IDNA2008 protocol suite -- which comprises RFC 5890 (Definitions/Framework), RFC 5891 (Protocol), RFC 5892 (Unicode Code Points), and RFC 5893 (Right-to-Left Bidi Rules), operating atop RFC 3492 (Punycode). Where RFC 5890--5893 state normative rules, RFC 5894 explains why IDNA2003 (RFC 3490) required replacement and why specific structural trade-offs were chosen.

## 2. Why IDNA2008 Replaced IDNA2003

RFC 5894 documents several structural limitations of IDNA2003 that forced a redesign:

1. **Unicode Version Coupling**: IDNA2003 pinned its Stringprep/Nameprep tables to Unicode 3.2, preventing straightforward adoption of newer Unicode versions and scripts without re-issuing the core standard. IDNA2008 replaces static tables with rule-derived code-point properties (`PVALID`, `CONTEXTJ`, `CONTEXTO`, `DISALLOWED`, `UNASSIGNED` in RFC 5892) so newer Unicode releases can be evaluated algorithmically.
2. **Inclusion vs. Exclusion Model**: IDNA2003 used a blocklist (allow everything not explicitly prohibited), which inadvertently admitted symbols, punctuation, and problematic characters. IDNA2008 flips to an explicit inclusion model (`PVALID` and contextual rules) focused on characters used to write words in natural languages.
3. **Elimination of Irreversible Wire Mapping**: IDNA2003's built-in mapping conflated distinct characters (such as German Eszett or Greek final sigma) and broke 1-to-1 reversibility between U-labels and A-labels. IDNA2008 removes mapping from the normative protocol (deferring optional UI ergonomics to RFC 5895) and enforces strict symmetry between valid U-labels and A-labels.
4. **Right-to-Left (Bidi) Script Defects**: IDNA2003's Bidi criteria broke legitimate labels in several RTL scripts, motivating the revised contextual Bidi rules in RFC 5893.

## 3. Ongoing Unicode Evolution

Because IDNA2008 derives code-point validity from Unicode character properties, each new Unicode release requires reviewing newly assigned code points and rare property changes (as tracked in ongoing IETF Unicode-review drafts) to preserve backwards stability: existing valid labels must not be silently invalidated while ambiguous or newly composed sequences are scrutinized.

## 4. Relevance to developing-today/code

For DNS, TLS certificate SANs, and internationalization checks in `developing-today/code`:

1. Treat IDNA2008's inclusion-first model (`PVALID` / `CONTEXTJ` / `CONTEXTO`) as the baseline for domain validation rather than legacy IDNA2003/Nameprep behavior.
2. Preserve 1-to-1 U-label <-> A-label symmetry in canonical storage and security comparisons, keeping any user-input mapping strictly at the UI edge.

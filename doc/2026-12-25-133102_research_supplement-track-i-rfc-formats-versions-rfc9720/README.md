# RFC Formats and Versions Policy Supplement (RFC 9720)

- **Batch**: 21513-b680 (Track I: I898-I900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9720, _RFC Formats and Versions_ (January 2025, Informational, Editorial Stream / RSWG & RSAB)
- **Authors**: P. Hoffman, H. Flanagan
- **Obsoletes / Updates**: Obsoletes RFC 7990; updates RFC 9280 (subsequently updated by RFC 9920)
- **Source URL**: https://www.rfc-editor.org/info/rfc9720/
- **DOI**: https://doi.org/10.17487/RFC9720

## 1. Terminology Refactoring from RFC 7990 (I898)

RFC 9720 replaces the overloaded RFC 7990 phrase "canonical format" with four unambiguous terms and adopts **RFCXML** (replacing "xml2rfc version 3") and **RFC Production Center (RPC)** (replacing "RFC Editor" for publishing duties):

| Term                    | Definition                                                                                                                                                            |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Definitive format**   | RFCXML (RFC 7991), self-contained XML with all external includes expanded, no `<artwork>`/`<sourcecode>` `src` attributes, and no comments or processing instructions |
| **Definitive version**  | A published RFC encoded in the definitive format (may include SVG line art per RFC 7996 and non-ASCII characters per RFC 7997)                                        |
| **Publication format**  | Rendered output format: currently HTML, plain text, and PDF                                                                                                           |
| **Publication version** | A published RFC rendered in one of the publication formats from the definitive version                                                                                |

Note: RFC 8651 (October 2019) was the first RFC published under the RFC 7990 XML-first model.

## 2. Reissuance Policy Update to RFC 9280 (I899)

RFC 9720 updates RFC 9280 Section 7.6 from strict immutability ("Once published, RFC Series documents are not changed") to controlled reissuance:

- **Section 7.6 (Updated)**: _"Once published, RFCs may be reissued, but the semantic content of publication versions shall be preserved to the greatest extent possible."_
- **Section 7.8 (New - Consistency)**: _"RFCs are copyedited, formatted, and then published. They may be reissued to maintain a consistent presentation."_

The RPC may update a definitive RFCXML file for schema upgrades, XML bug fixes, or rendering-tool changes, keeping a public log with dates and brief rationales. Publication versions may be regenerated to preserve presentation consistency while balancing semantic-drift risk.

## 3. Archiving and Security Integrity Controls (I900)

- **Historical Archiving (Section 4)**: The RPC must retain archived sets of all prior definitive versions and publication versions, accessible via the same access methods as current versions, with explicit creation/reissuance dates on every archived set.
- **Integrity Risk Mitigation (Section 6)**: Permitting edits or regeneration of published RFCs introduces risk of unintended semantic corruption from XML editing errors or toolchain regressions. The RPC is responsible for identifying, tracking, and actively mitigating these risks, and downstream tooling implementors are warned not to assume all format/policy evolutions will remain backwards compatible.

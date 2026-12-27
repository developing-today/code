# RFC 9920: RFC Editor Model (Version 3)

## 1. Document Metadata

- **RFC Number:** RFC 9920
- **Title:** RFC Editor Model (Version 3)
- **Authors:** P. Hoffman (ICANN), A. Rossi (RSCE)
- **Published:** February 2026
- **Category:** Informational
- **Stream:** Editorial Stream
- **DOI:** `10.17487/RFC9920`
- **Obsoletes:** RFC 9280
- **Updates:** RFC 7841, RFC 7991, RFC 7992, RFC 7993, RFC 7994, RFC 7995, RFC 7996 (obsoleted by RFC 9896), RFC 7997, RFC 8729, RFC 8730, RFC 9720
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9920/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 2. Overview and Scope

RFC 9920 specifies Version 3 of the RFC Editor Model, obsoleting RFC 9280 and updating eleven earlier RFCs governing RFC publication, formatting, and administration. The model separates the RFC Editor function into two high-level operational responsibilities:

1. **Policy Definition:** Performed jointly by the **RFC Series Working Group (RSWG)** and the **RFC Series Approval Board (RSAB)** for high-level policies governing the RFC Series.
2. **Policy Implementation:** Performed by the **RFC Production Center (RPC)**, which operates under contractual oversight by the **IETF Administration LLC (IETF LLC)** as established in RFC 8711.

This specification captures governance roles, approval mechanics, conflict resolution, consumer-focused obligations, document reissuance, and Editorial Stream rules.

## 3. Governance Architecture

### 3.1 Policy Definition: RSWG and RSAB

- **RFC Series Working Group (RSWG):**
  - Open working group for proposing and developing high-level RFC Series policies.
  - Chaired by two chairs appointed by the IESG and IAB.
  - Operates under rough consensus principles per RFC 2418.
  - Purview (Section 3 / Section 1.4): RSWG and RSAB policies govern high-level series policy and explicitly exclude detailed technical specifications for tools, formats, or internal RPC processes.
- **RFC Series Approval Board (RSAB):**
  - **Voting Members (5):** One representative each from the IETF, IAB, IRTF, and Independent Submission streams, plus the **RFC Series Consulting Editor (RSCE)**.
  - **Non-Voting Ex Officio Members:** IETF Executive Director and a representative of the RPC.
  - **Ballot Positions:** `YES`, `CONCERN`, or `RECUSE`.
  - **Approval Threshold:** A proposal is approved when it receives zero `CONCERN` positions, or at least 3 `YES` votes following discussion of any raised `CONCERN` positions.
  - **Community Review:** Before final approval, proposals undergo a community Call for Comments of at least 2 weeks on `rfc-interest@rfc-editor.org` (Section 3.2.3).

### 3.2 Policy Implementation: RPC and IETF LLC

- **RFC Production Center (RPC):** Executes day-to-day editing, production, publication, and archiving of RFCs across all streams, and maintains the RFC Editor website and tooling.
- **IETF LLC:** Provides contractual, financial, and administrative oversight of the RPC per RFC 8711, without directing technical or editorial policy decisions.
- **Terminology Normalization (Section 1.5):** Updates RFCs 7991 through 7997 by replacing legacy references to "RFC Editor" and "RFC Series Editor" with "RFC Production Center (RPC)".

## 4. Key Updates Relative to RFC 9280

| Area                       | RFC 9920 Section          | Normative / Governance Change                                                                                                                                                                                             |
| -------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| RPC Tooling and Code       | Sec 1.2.1, Sec 4.3        | RPC develops tools, processes, and detailed technical specs (text, graphics, XML grammar) when no governing RFC exists; MUST document decisions publicly with rationale and consult RSAB for policy interpretation.       |
| Conflict Resolution        | Sec 1.2.2, Sec 4.4        | Both document-level and editorial-tooling-level conflicts appeal to RSAB. RSAB decisions may be appealed to the IAB within 30 days on grounds of process failure or policy misinterpretation.                             |
| RFC Consumers              | Sec 1.2.3, Sec 3.3        | Recognizes RFC consumers as constituent stakeholders distinct from IETF/IRTF participants. The RFC Editor website MUST primarily focus on consumers, and consumers MUST NOT be required to become IETF/IRTF participants. |
| Reissuance and Consistency | Sec 1.3, Sec 7.6, Sec 7.8 | Updates RFC 9720: published RFCs may be reissued to maintain consistent presentation while preserving semantic content to the greatest extent possible (Section 2.2 of RFC 9720).                                         |
| Policy Purview Boundary    | Sec 1.4, Sec 3            | Explicitly excludes detailed technical specifications from RSWG/RSAB policy scope so RPC retains operational agility.                                                                                                     |
| Legacy Format RFCs         | Sec 1.5                   | Updates RFCs 7991-7997 to assign operational responsibility to the RPC.                                                                                                                                                   |

## 5. Editorial Stream Rules and Evolution

- **Category Restriction (Section 6):** Documents published in the Editorial Stream are **Informational only**; the stream does not publish Standards Track or Best Current Practice (BCP) documents.
- **Boilerplate Approval (Section 3.2.6):** Editorial Stream boilerplate requires approval from the stream, RSAB, RPC, and the IETF Trust.
- **Updating the Model (Section 8):** Future updates to RFC 9920 require agreement from both the IAB and the IESG, and confirmation that the IETF LLC has no implementation objection.

## 6. Security and IANA Considerations

- **Security Considerations:** RFC 9920 is an organizational and governance specification; operational integrity relies on transparent public documentation of RPC tooling decisions, open community review on `rfc-interest@rfc-editor.org`, and bounded 30-day IAB appeal mechanisms.
- **IANA Considerations (Section 11):** RFC 9920 has no IANA actions.

## 7. Implementation Checklist for Repo Consumers

- Treat `RFC 9920` as the authoritative reference for RFC Editor Model v3 (superseding `RFC 9280`).
- When referencing RFC formatting and XML grammar governance (RFCs 7991-7997), attribute operational ownership to the **RPC** rather than the legacy RFC Series Editor role.
- When tracking Editorial Stream documents, enforce Informational-only status and note the RSAB 5-voter (`0 CONCERN` or `>= 3 YES`) approval rule.

# RFC 9945: IETF Community Moderation

- **RFC:** 9945 (BCP 245)
- **Title:** IETF Community Moderation
- **Status:** Best Current Practice (IETF Stream)
- **Stream / Area / Working Group:** IETF / General Area (GEN) / MODeration PrOceDures (MODPOD) WG
- **Published:** February 2026
- **Editors:** L. Eggert (Mozilla), E. Lear (Cisco Systems)
- **Obsoletes:** RFC 3683 (PR-actions), RFC 3934 (WG mailing list moderation)
- **Updates:** RFC 2418 (Section 6.1), RFC 9245 (obsoletes Section 3 and Section 4 paragraph 2)
- **DOI:** `10.17487/RFC9945`
- **Source:** https://www.rfc-editor.org/info/rfc9945/

## 1. Purpose, Scope, and Guiding Philosophy

RFC 9945 (BCP 245) establishes a unified moderation framework across all public online IETF fora -- including mailing lists, chat groups, GitHub and GitLab repositories, wikis, and issue trackers -- replacing the narrower legacy mechanisms of RFC 3683 and RFC 3934. It does not automatically apply to the IRTF, IAB, RSWG, RSAB, or Independent Stream unless explicitly adopted by agreement. Operational enforcement begins once the IESG approves the moderator team's public procedures (Section 4).

- **Guiding philosophy (Section 1.2):** "The IETF community will treat people with kindness and grace, but not endless patience." Moderation aims to maintain an open, constructive, and non-hostile working environment rather than to punish participants. Holding a viewpoint outside rough consensus (RFC 7282) is explicitly NOT disruptive behavior.

## 2. IETF Moderator Team Structure

- **Appointment and recall (Section 2):** Appointed and recalled by the IESG. Initially consists of at least 5 individuals selected with time-zone and geographic diversity to target initial responses within a few hours.
- **Eligibility exclusions:** Current members of the IESG, IAB, NomCom-appointed bodies (such as the IETF Trust and IETF LLC Board), and IETF LLC staff or contractors are excluded from serving on the moderator team.
- **Training and support:** Moderator training is funded through the IETF LLC under RFC 8711.

## 3. Roles, Boundaries, and Out-of-Scope Actions

| Role / Boundary                             | Responsibility                                                                                                                                                                                                                      |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Forum administrators (WG chairs by default) | Hold primary day-to-day moderation responsibility for their administered fora.                                                                                                                                                      |
| IETF Moderator Team                         | Establishes public moderation procedures; directly manages plenary fora (IETF discussion, IETF Last Call, plenary chat) and unadministered fora; intervenes when administrators are unresponsive or disruption spans multiple fora. |
| Spam handling (Section 3.2)                 | Unsolicited bulk messages and spam are handled under the IESG Spam Statement without requiring extra moderation reporting.                                                                                                          |
| Out of scope (Section 3.1)                  | Datatracker account removal, restricting in-person/virtual/hybrid meeting participation, content removal or redaction, and non-IETF or private communications.                                                                      |

## 4. Procedures, Transparency, Appeals, and Reinstatement

- **Available actions (Section 4):** Moderators and administrators have broad latitude, including rate-limiting, message pre-review, private or public admonishment, and temporary or indefinite suspension of posting or participation privileges.
- **Mandatory reporting:** Every privilege-restricting action MUST be reported immediately to the affected individual, relevant forum administrators, and the moderator team, and periodically to the IESG. Suspensions exceeding 14 days MUST be reported to the affected forum (or sooner if requested by the suspended individual). Periodic aggregate community reports provide ongoing transparency.
- **Appeals chain:** Moderation actions may be appealed up the standard RFC 2026 Section 6.5.1 / 6.5.4 chain: responsible Area Director (or IETF Chair) -> IESG -> IAB.
- **Reinstatement after indefinite suspension:** A suspended participant may request reinstatement no earlier than 1 year after the suspension decision and annually thereafter. Denials of reinstatement are non-appealable because reinstatement is treated as a grace rather than a right.

## 5. Coordination with the Ombudsteam and IETF LLC

- **Ombudsteam (Section 5):** Community moderation complements -- and does not replace -- the IETF Ombudsteam anti-harassment process (RFC 7776).
- **IETF LLC emergency legal-risk actions:** In rare emergencies involving credible threats of harm, illegal content, or acute legal-threat risk, the IETF LLC may take immediate moderation actions that cannot be overridden by the moderator team or IESG; such actions are reviewable solely by the IETF LLC Board per RFC 8711 Section 4.7.
- **IANA Considerations (Section 7):** RFC 9945 requires no IANA actions.

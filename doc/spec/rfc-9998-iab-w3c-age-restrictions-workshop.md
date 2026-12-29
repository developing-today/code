# RFC 9998: Report from the IAB/W3C Workshop on Age-Based Restrictions on Content Access

- **Document:** [RFC 9998](https://www.rfc-editor.org/info/rfc9998/)
- **DOI:** `10.17487/RFC9998`
- **Status:** Informational (IAB Stream)
- **Date:** June 2026
- **Authors:** M. Nottingham (IAB, PC Co-Chair), M. Thomson (W3C TAG, PC Co-Chair)
- **Relationships:** Proceedings report of the October 2025 IAB/W3C Workshop (`agews`); views reflect workshop participants under the Chatham House Rule and not formal IAB/W3C consensus

## 1. Purpose and Scope

RFC 9998 documents the October 2025 three-day IAB/W3C Workshop on Age-Based Restrictions on Content Access, which convened technologists, civil-society advocates, industry representatives, and regulators to examine the technical, architectural, and human-rights trade-offs of age-based content access controls without taking a policy position on whether restrictions should be enacted.

## 2. Core Architectural Roles (Section 3.2)

Workshop participants decomposed age-restriction architectures into four distinct functional roles (plus jurisdiction determination, often relying imperfectly on IP geolocation):

| Role                | Responsibility                                                                                                  |
| ------------------- | --------------------------------------------------------------------------------------------------------------- |
| **Verifier**        | Determines whether a person falls within a target age range (encompasses all age assurance methods).            |
| **Enforcer**        | Prevents a person who does not satisfy the verifier from accessing restricted content or services (age gating). |
| **Policy Selector** | Determines which legal, parental, or preference-based policies apply to the user.                               |
| **Rater**           | Classifies whether content or services require age restrictions and which age ranges apply.                     |

## 3. Shared Vocabulary (Section 3.3, aligned with ISO/IEC 27566-1)

- **Age assurance:** Umbrella term for any mechanism providing information about a person's age (preferring age ranges over exact birthdates for privacy).
- **Age verification:** High-assurance check, typically backed by official or government-issued digital credentials.
- **Age estimation:** Probabilistic inference from physical or behavioral signals (most commonly ML-based facial age estimation), subject to false-acceptance vs. false-rejection trade-offs and demographic accuracy disparities (for example, NIST FATE findings on lower accuracy for certain populations).
- **Age inference:** Derivation from auxiliary records (such as email/phone history or account tenure).
- **Age gating:** Restricting access based on age determination (the Enforcer role).

## 4. Deployment Models and Key Architectural Trade-Offs (Sections 2 and 3)

1. **Service-Based (Interposed Third-Party) Model (Figure 1):** Browser visits Website (`Rater + Policy Selector`), is redirected to an external Age Assurance Service (`Verifier`), and returns to the Website (`Enforcer`). High path-dependence risk, repeated user friction, and risk of normalizing phishing-prone identity prompts on unfamiliar third-party sites.
2. **Parental-Control / On-Device Model (Figure 2):** Parental controls on the device act as `Verifier + Policy Selector + Enforcer`, using ratings from the website and/or device software. Improves consistency and usability, but raises concerns over OS/vendor centralization and historically low parental-control adoption.
3. **Network-Based Filtering:** Broad reach but coarse accuracy and substantial privacy/censorship risks.
4. **No Single Method Suffices (Section 3.5):** Government IDs exclude uncredentialed or stateless people; estimation models misclassify users near thresholds and amplify demographic bias; inference fails on sparse data. Layered/waterfall checks reduce friction initially but impose cumulative privacy costs on users forced into fallback tiers. Any system faces motivated circumvention ("advanced persistent teenagers").
5. **Privacy-Enhancing Technologies (PETs) and Trust (Section 3.4):** Zero-knowledge proofs (ZKPs) and anonymous credentials can achieve issuer-verifier and verifier-verifier unlinkability, reducing trust in individual actors, but do not solve circumvention, censorship repurposing, credential exclusion, or software-implementation trust concentration.
6. **Beyond Technical Blocking (Section 3.7):** Binary blocking lacks nuance (for example, distinguishing supportive vs. harmful material on sensitive topics) and cannot replace parental, educational, and age-appropriate design measures.

## 5. Risk Taxonomy and Desirable Properties (Appendices C and D)

- **Potential Impacts (Appendix C):** Categorizes risks across six dimensions: impact on children (displacement to less safe spaces), ecosystem (centralization, Internet fragmentation, chilling effects, pervasive verified logins), deployment (conflict of laws, VPN spillover, scope creep), security/privacy (data breaches, fingerprinting, phishing normalization), equity (exclusion of vulnerable/stateless groups, loss of anonymity), and society (surveillance and censorship air cover).
- **Desirable Properties (Appendix D):** Catalogs eight property groups -- Functional, Accountability/Transparency (auditability, appeal mechanisms), Privacy/Security (unlinkability, purpose limitation, phishing resistance), Equity (inclusive, open devices, user choice), Jurisdiction/Geopolitical (no single power concentration), Usability, Implementation/Deployment (decentralized, no single root of trust), and General (open standards, resistance to surveillance/censorship repurposing) -- noting that several properties are in inherent tension.

## 6. Security and IANA Considerations (Sections 4 and 5)

- **Security:** Age verification architectures carry major Internet-wide security and privacy risks (data breaches, credential harvesting/phishing normalization, tracking vectors, and centralized roots of trust; Section 3.4).
- **IANA:** No IANA actions.

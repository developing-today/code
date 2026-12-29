# RFC 9969: Report from the IAB Workshop on AI-CONTROL

- **RFC:** [RFC 9969](https://www.rfc-editor.org/info/rfc9969/)
- **DOI:** `10.17487/RFC9969`
- **Status:** Informational (IAB Stream)
- **Published:** May 2026
- **Authors:** M. Nottingham, S. Krishnan
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9969 summarizes the proceedings and recommended standards work from the IAB **AI-CONTROL Workshop**, held September 19-20, 2024 in Washington, D.C. under the Chatham House Rule. The workshop brought together technical experts, AI vendors, content publishers, civil society advocates, and policymakers to examine practical mechanisms for expressing and communicating content owners' preferences regarding AI crawling, training, and inference (including regulatory drivers such as the EU AI Act, Regulation (EU) 2024/1689).

## 2. Core Problem Analysis (Section 2)

Participants agreed the current uncoordinated state of AI opt-out leaves "no one better off": publishers must track diverging vendor-specific policies and increasingly resort to IP blocking or paywalls, risking "locking down the Web" and collateral damage to non-AI uses such as search indexing.

- **Crawl Time vs. Inference Time (Section 2.1):**
  - _Multiple Uses for Crawl Data:_ Shared crawlers (search + AI) and third-party crawl corpora decouple data collection from downstream AI consumption. Unlike search (which drives return traffic), many publishers see AI training as non-symbiotic.
  - _Application of Preferences:_ General-purpose foundation models cannot selectively exclude portions of training data at inference time for downstream use restrictions (e.g., "non-commercial only"). Changing preferences over time also cannot easily be retroactively applied to already-trained models, making opt-out regimes "sticky" for legacy content.
- **Trust Deficit (Section 2.2):** Disconnection between stated preferences and enforcement, lack of source attribution, weak incentives to contribute data, and absence of compliance auditing drive aggressive active blocking.

## 3. Preference Attachment Mechanisms & Vocabulary (Sections 2.3-2.4)

| Mechanism                              | Strengths                                                                                     | Identified Limitations                                                                                                                                               |
| :------------------------------------- | :-------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`robots.txt` (RFC 9309, Sec 2.3.1)** | Widely recognized by AI vendors and content owners                                            | Lacks per-item granularity on large multi-creator platforms; controlled by site admins rather than individual creators; does not travel when content is copied/moved |
| **Embedded Metadata (Sec 2.3.2)**      | Granular; travels with content across sites and offline (HTML `<meta>`, image XMP, XML/JSON)  | Frequently stripped for size/performance or privacy; unusable for plain text or multi-author web feeds; requires cross-SDO coordination                              |
| **Content Registries (Sec 2.3.3)**     | Decoupled from hosting location via robust fingerprinting/hashes; survives metadata stripping | Difficult to deploy and operate at open Internet scale beyond closed vertical ecosystems                                                                             |

- **Vocabulary (Section 2.4):** Existing proposals are fragmented and ambiguous; participants broadly agreed that an overly complex vocabulary is unlikely to succeed.

## 4. Recommended IETF Standards Scope (Section 3.1)

Participants concluded that "robots.txt is broken and we broke it," and proposed a focused initial IETF standards program:

1. **Location-based website attachment** (in `robots.txt` or a similar mechanism).
2. **Embedded attachment in IETF-controlled formats** (e.g., HTTP headers), coordinated with external SDOs for non-IETF formats such as HTML.
3. **A simple, common core vocabulary** defining preference semantics.
4. **Combination/precedence rules** defining how preferences discovered from multiple attachment mechanisms interact.

**Explicitly Out of Initial Scope (Section 3.1.1):**

- Enforcement mechanisms for preferences
- Registry-based solutions
- Identifying or authenticating crawlers and/or content owners
- Audit or transparency mechanisms

## 5. IANA and Security Considerations (Sections 4-5)

- **IANA Considerations:** No IANA actions.
- **Security Considerations:** As a workshop report, RFC 9969 does not directly impact Internet security.

## 6. Design Implications Checklist

- [ ] Keep AI preference vocabularies minimal and unambiguous rather than encoding complex downstream inference-time licensing permutations.
- [ ] Support combining preferences discovered from multiple attachment points (location-based `robots.txt` + HTTP headers / embedded metadata) with deterministic precedence rules.
- [ ] Separate crawler preference signaling from authentication, enforcement, and auditing layers.

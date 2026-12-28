# Track B Research Supplement: IETF Meeting Venue Requirements Review (RFC 9712 / BCP 226)

- **Batch**: `21513-b678`
- **Track & Items**: Track B (`B898-B900`)
- **Primary Source**: [RFC 9712: BCP 226: IETF Meeting Venue Requirements Review](https://www.rfc-editor.org/info/rfc9712/)
- **DOI**: `https://doi.org/10.17487/RFC9712`
- **Metadata**: January 2025, Best Current Practice (updates RFC 8718 and RFC 8719), Individual Submission (IETF Stream), Authors: J. Daley, S. Turner
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9712 (part of BCP 226) updates the IETF's operational governance for plenary meeting site selection originally codified in RFC 8718 and RFC 8719 (drafted in 2018, published in 2020). Driven by post-pandemic hospitality contracting shifts, short-term rental competition, and post-meeting participant survey data, it replaces the high-friction exploratory meeting consensus gate, operationalizes measurable proximity criteria, relaxes rigid hotel room-block minimums, clarifies overflow hotels as optional, and refocuses on-site ad hoc collaboration spaces on in-facility hallway seating.

## 2. Five Concrete Policy Updates (Sections 2-4)

1. **Exploratory Meetings Process (Section 3, updates RFC 8719 Section 4)**:
   - Under the `1-1-1-*` rotation policy (North America, Europe, Asia, plus exploratory `"*"`), previously requiring formal community consensus for an exploratory city created a higher bar than standard regional meetings while proving orthogonal to actual attendance viability.
   - Replacement rule: The IETF Administration Support Activity (IASA) schedules exploratory meetings through its standard suitability assessment and community consultation process, deferring to the IESG only if the core RFC 8718 objective of `"why we meet"` is at risk, while ensuring exploratory frequency does not disproportionately displace `1-1-1` regions.
2. **Clarifying `"Close Proximity"` vs. `"One-Roof"` Preference (Section 4.1, clarifies RFC 8718)**:
   - Analyzes the economic trade-off between `"One-Roof"` conference hotels (free meeting space via large room blocks, cohesive community, single vendor contact, higher participant room rates) and standalone convention centers (wider city/country eligibility, lower local hotel rates, IASA pays meeting-space rental and multi-vendor overhead).
   - Operational definition: When using a convention center or non-attached facility, `"close proximity"` means a **walk of no longer than 10 minutes** that is **safe early in the morning and late at night** (consistent with RFC 8718 Section 3.2.2's 5-10 minute walkability test).
3. **Flexible Room-Block Sizing (Section 4.2, updates RFC 8718 Section 3.2.4)**:
   - Post-COVID hospitality contracts frequently require full advance payment and strict occupancy guarantees while short-term apartment rentals reduce hotel block uptake.
   - Replaces the rigid `"one-third or more of projected meeting attendees"` threshold with `"sufficient rooms to meet the expected demand"` to curb unused-block financial exposure.
4. **Overflow Hotels Made Explicitly Optional (Section 4.3, clarifies RFC 8718)**:
   - Historical overflow hotel contracts saw chronic underutilization and financial risk; IASA is directed to treat Overflow Hotels as an entirely optional discretionary feature.
5. **Ad Hoc Space, Lounge, and Terminal Room Modernization (Section 4.4, updates RFC 8718 Sections 3.2.2 & 3.2.4)**:
   - Survey data showed dedicated lounges and staffed terminal rooms were lightly used relative to immediate in-hallway seating.
   - Updates RFC 8718 to require `"sufficient, easily accessible places within the Facility"` for ad hoc discussions and `"sufficient places within the Facility suitable for people to work online on their own devices"`.

## 3. Engineering & Governance Relevance for `developing-today/code`

- **Empirical Policy Refactoring (`B898`)**: Demonstrates replacing stale quantitative thresholds (`"one-third"`) and unmeasured consensus gates with outcome-oriented criteria backed by survey and utilization telemetry.
- **Explicit Trade-Off Documentation (`B899`)**: Models clear cost-allocation analysis (centralized organizer cost vs. participant cost) when updating operational contracts.
- **Measurable Acceptance Criteria (`B900`)**: Replacing vague terms (`"close proximity"`) with testable bounds (`<= 10-minute safe walk`) mirrors our spec-driven contract hygiene standards.

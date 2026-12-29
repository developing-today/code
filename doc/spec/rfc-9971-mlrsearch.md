# RFC 9971: Multiple Loss Ratio Search (MLRsearch)

- **RFC:** [RFC 9971](https://www.rfc-editor.org/info/rfc9971/)
- **DOI:** `10.17487/RFC9971`
- **Status:** Informational (IETF Stream; uses BCP 14 normative language for compliance)
- **Working Group / Area:** Benchmarking Methodology (BMWG) / Operations and Management Area (OPS)
- **Published:** August 2026
- **Authors:** M. Konstantynowicz (Cisco Systems), V. Polak (Cisco Systems)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9971 specifies the **Multiple Loss Ratio Search (MLRsearch)** benchmarking methodology as a faster, more repeatable, multi-goal alternative to classic single-ratio [RFC 2544](https://www.rfc-editor.org/info/rfc2544) Binary Search for data-plane throughput, specifically targeting software-based networking Devices Under Test (DUTs) running inside noisy commodity CPU Systems Under Test (SUTs). It does **not** change or obsolete RFC 2544, and can be configured for unconditional RFC 2544 or ETSI TST009 compliance.

## 2. Abstract Architecture and Core Quantities (Sections 4.2-4.9)

MLRsearch decomposes any compliant test procedure into three abstract components:

1. **Manager:** Configures the SUT/DUT and Measurer (including constant `Traffic Profile`), invokes the Controller once per Search, and emits the **Test Report** (which MUST state all units, SUT/DUT configuration, deviations from RFC 2544 Section 23 Trial phases, applied Search Goal attributes, and clearly mark any Irregular Goal Results).
2. **Controller:** Receives `Controller Input` (REQUIRED: list of `Search Goals`; OPTIONAL: `Max Load`, `Min Load`), iteratively issues `Trial Input` (`Trial Duration`, `Trial Load` -- MUST NOT add optional attributes), and returns `Controller Output` (`Search Result` mapping each Search Goal to a `Regular` or `Irregular` `Goal Result`).
3. **Measurer:** Executes one Trial per `Trial Input` and returns `Trial Output` (REQUIRED: `Trial Loss Ratio`, `Trial Effective Duration` [defaults to `Trial Duration`], `Trial Forwarding Rate = Trial Load * (1 - Trial Loss Ratio)`).

### Required Search Goal Attributes (Section 4.6.7)

- **`Goal Final Trial Duration`** (> 0): Minimum Trial Duration for a `Full-Length Trial` (shorter Trials are `Short Trials`).
- **`Goal Duration Sum`** (> 0): Minimum summed `Trial Effective Duration` guaranteeing Load Classification at `Goal Final Trial Duration`.
- **`Goal Loss Ratio`** (in `[0, 1)`): Threshold separating `Low-Loss Trial` (`<=`) from `High-Loss Trial` (`>`).
- **`Goal Exceed Ratio`** (in `[0, 1)`, RECOMMENDED `0.5` for explainability/low variance): Maximum tolerated fraction of Trial Effective Duration with High-Loss Trials at a Lower Bound.
- Optional attributes include `Goal Width` (stopping precision; RECOMMENDED relative difference `>= Goal Loss Ratio`) and `Goal Initial Trial Duration`.

## 3. Compliance Profiles (Section 4.10)

| Profile                                         | `Goal Final Trial Duration` | `Goal Duration Sum` | `Goal Loss Ratio` | `Goal Exceed Ratio` |
| :---------------------------------------------- | :-------------------------: | :-----------------: | :---------------: | :-----------------: |
| **RFC 2544 Unconditional (Sec 4.10.2)**         |            `60s`            |        `60s`        |       `0%`        |        `0%`         |
| **ETSI TST009 (`z=inf, max(r)=2`, Sec 4.10.3)** |            `60s`            |       `120s`        |       `0%`        |        `50%`        |

## 4. Load Classification & Conditional Throughput (Sections 4.7-4.8, 6, Appendices A-B)

- **Load Classification (Section 6.1, Appendix A):** For a given Load and Search Goal, Short High-Loss Trials are balanced against Short Low-Loss Trials using `exceed_coefficient = goal_exceed_ratio / (1.0 - goal_exceed_ratio)`:
  - `positive_excess_s = max(0.0, short_high_loss_s - short_low_loss_s * exceed_coefficient)`
  - `effect_high_loss_s = full_length_high_loss_s + positive_excess_s`
  - `effect_whole_s = max(full_length_low_loss_s + effect_high_loss_s, goal_duration_s)`
  - `quantile_duration_s = effect_whole_s * goal_exceed_ratio`
  - `pessimistic_is_lower = (effect_whole_s - full_length_low_loss_s) <= quantile_duration_s`
  - `optimistic_is_lower = effect_high_loss_s <= quantile_duration_s`
  - Both `True` -> **Lower Bound**; both `False` -> **Upper Bound**; otherwise -> **Undecided**.
- **Loss Inversion & Relevant Bounds (Sections 4.8.1-4.8.2, 5.3):** To remain conservative under multi-goal Loss Inversion (where a larger Load tests as Lower Bound while a smaller Load is an Upper Bound):
  - **`Relevant Upper Bound`:** Smallest Load classified as an Upper Bound.
  - **`Relevant Lower Bound`:** Largest Load classified as a Lower Bound that is **strictly smaller than the Relevant Upper Bound**.
- **Conditional Throughput (Section 6.2, Appendix B):** Computed at the Relevant Lower Bound over `Full-Length Trials` sorted by ascending `Trial Loss Ratio`, consuming `whole_s * (1.0 - goal_exceed_ratio)` of effective duration to pick `quantile_loss_ratio`, yielding `intended_load * (1.0 - quantile_loss_ratio)`. Protects against counterintuitive over-reporting past hard NIC/interface limits (Section 5.6.1).

## 5. Security and IANA Considerations (Sections 7-8)

- **IANA Considerations:** No IANA actions.
- **Security Considerations:** Lab-only isolated benchmarking topology MUST NOT forward test traffic into production or management networks; DUT/SUT SHOULD NOT include benchmark-only "fast-track" modes.

## 6. Conformance Checklist

- [ ] Keep `Trial Input` strictly to `(Trial Duration, Trial Load)` with no extra optional attributes.
- [ ] Implement exact Appendix A Load Classification (`optimistic_is_lower`, `pessimistic_is_lower`) and Appendix B Conditional Throughput algorithms, validated against Appendix C worked tables (Points 1-6).
- [ ] Enforce conservative `Relevant Lower Bound < Relevant Upper Bound` semantics under multi-goal Loss Inversion.
- [ ] Require Test Reports to declare all units, multi-interface conversion factors, SUT/DUT configuration, RFC 2544 deviations, all Search Goal parameters, and explicit Regular vs. Irregular Goal Result markers.

# RFC 9544: Precision Availability Metrics (PAMs) for Services Governed by SLOs

- **Status:** Informational (March 2024)
- **Working Group / Area:** IPPM / Operations and Management Area (OPS)
- **Authors:** G. Mirsky, J. Halpern, X. Min, A. Clemm, J. Strassner, J. Francois
- **DOI:** `10.17487/RFC9544`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9544/
- **Related Standards:** RFC 9543 (IETF Network Slice Framework), RFC 3198 (SLA/SLO Terminology), RFC 7011 / RFC 7012 (IPFIX), RFC 8911 / RFC 8912 (Performance Metrics Registry), ITU-T G.826

## 1. Overview & Motivation

Traditional interface counters (RFC 2863 / RFC 8343) and flow records (IPFIX, RFC 7011) report raw traffic volume and duration without assessing whether a flow met its contracted Service Level Objectives (SLOs). Storing raw per-packet time series for after-the-fact SLO compliance analysis is expensive at scale.

RFC 9544 defines **Precision Availability Metrics (PAMs)** -- compact, actionable flow-level metrics that directly measure compliance with active SLOs (e.g., for RFC 9543 Network Slice Services). Under PAMs, a service is treated as **unavailable whenever its SLOs are violated**, even if basic packet connectivity remains up. "Precision" refers to assessing strict compliance against SLO thresholds, not measurement-tool accuracy. Service Level Expectations (SLEs) are out of scope.

## 2. Core Interval & Packet Metrics (Section 3.1)

A fixed measurement time-unit interval (configurable per session, e.g., 1 second per ITU-T G.826 or decamilliseconds for latency-sensitive flows) is classified into one of three mutually exclusive categories:

| Metric / Classification                | Definition                                                                                                            |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **Violated Interval (`VI`)**           | Time interval during which at least one performance parameter degraded below its configurable **optimal** threshold.  |
| **Severely Violated Interval (`SVI`)** | Time interval during which at least one performance parameter degraded below its configurable **critical** threshold. |
| **Violation-Free Interval (`VFI`)**    | Time interval during which all performance parameters remained at or better than their pre-defined optimal levels.    |

### Basic Counters

- **Interval Counts:** `VI count`, `SVI count`, `VFI count`.
- **Packet Counts:** `VPC` (Violated Packets Count) and `SVPC` (Severely Violated Packets Count), distinguishing isolated single-packet queue spikes from sustained multi-packet degradation and aiding statistical SLO evaluation.

## 3. Derived PAMs (Section 3.2)

Modeled after Mean Time Between Failure (MTBF) where a "failure" is an SLO violation:

- **Current-Compliance / Trending Metrics (for both VI and SVI):**
  - Time since the last `VI` / `SVI`.
  - Number of packets since the last violated / severely violated packet.
- **Mean Inter-Violation Metrics (for both VI and SVI):**
  - Mean time between consecutive `VI`s / `SVI`s.
  - Mean SLO-compliant packets between consecutive `VI`s / `SVI`s.
- **Historic Compliance Ratios:**
  - **Violated Interval Ratio (`VIR`):** `(VI count + SVI count) / total time unit intervals` across availability periods in a fixed measurement session.
  - **Severely Violated Interval Ratio (`SVIR`):** `SVI count / total time unit intervals` across availability periods in a fixed measurement session.

## 4. Service Availability State Model Considerations (Section 3.3)

While a normative state machine is out of scope, RFC 9544 defines two hysteresis configuration parameters for an optional two-state (`available` / `unavailable`) service FSM:

- **Unavailability threshold:** Number of successive violated intervals required to transition from `available` to `unavailable`.
- **Availability threshold:** Number of successive violation-free intervals required to transition back from `unavailable` to `available`.

## 5. Statistical SLOs & Future Work (Sections 4 & 6)

For multi-tiered statistical SLAs (e.g., latency `<= 30 ms` for all packets, `<= 25 ms` for 99.999%, `<= 20 ms` for 99%), individual packets in intermediate tiers are not standalone violations; assessing compliance requires bucketed histogram metrics corresponding to SLA tiers.

Identified future extensions include:

- A **YANG data model** for configuring and retrieving PAMs over NETCONF/RESTCONF.
- **IPFIX Information Elements** for exporting PAMs alongside flow records.
- Second-order metrics (e.g., longest consecutive SVI disruption) and SLO-aligned **histogram metrics**.

## 6. Security & IANA Considerations

- **Security (Section 8):** SLO-compliance instrumentation is a high-value tampering target (false compliance or false non-compliance). Both the measurement instrumentation and the SLO / severity-threshold configuration settings MUST be secured and unambiguously bound to each metric instance. If SLO-to-PAM binding cannot be guaranteed, implementations should collect neutral service-level statistics (such as raw latency histograms) instead of violation labels.
- **IANA (Section 7):** No IANA actions.
